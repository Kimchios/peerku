%% @doc One process per client connection.
%%
%% Lifecycle (see docs/protocol/wire-protocol.md):
%%
%%   hello, then ClientHello, then challenged, then AuthResponse, then authenticated;
%%   or hello, then ResumeSession, then authenticated.
%%
%% The gateway never interprets message content and never looks at the peer's
%% IP address: it is not read, logged or forwarded anywhere.
-module(gateway_conn).
-behaviour(gen_server).

-export([start_link/3]).
-export([init/1, handle_call/3, handle_cast/2, handle_info/2, terminate/2]).

-include_lib("kernel/include/logger.hrl").
-include_lib("opentelemetry_api/include/otel_tracer.hrl").

-record(st, {
    socket,
    phase = hello :: hello | challenged | authenticated,
    claimed_user,
    claimed_device,
    user_id,
    device_id,
    registrations = 0 :: non_neg_integer,
    %% correlation id to {Kind, ClientRequestId}
    pending = #{} :: #{pos_integer() => {atom(), non_neg_integer()}}
}).

%% ---- ranch protocol ----------------------------------------------------------

start_link(Ref, Transport, Opts) ->
    {ok, proc_lib:spawn_link(?MODULE, init, [{Ref, Transport, Opts}])}.

init({Ref, _Transport, _Opts}) ->
    case ranch:handshake(Ref) of
        {ok, Socket} ->
            ok = ssl:setopts(Socket, [binary, {packet, 4},
                                      {packet_size, gateway_config:max_frame_bytes()},
                                      {active, once}]),
            gateway_metrics:inc_connection(),
            St = #st{socket = Socket},
            gen_server:enter_loop(?MODULE, [], St, timeout(St));
        {error, _Reason} ->
            %% scanners and plain TCP health probes: nothing to log, and the reason can carry the peer
            exit(normal)
    end.

handle_call(_Req, _From, St) -> {reply, {error, unknown_call}, St, timeout(St)}.
handle_cast(_Msg, St) -> {noreply, St, timeout(St)}.

%% ---- socket -----------------------------------------------------------------

handle_info({ssl, Socket, Data}, #st{socket = Socket} = St) ->
    ok = ssl:setopts(Socket, [{active, once}]),
    case gateway_proto:decode_client_frame(Data) of
        {ok, Frame} -> on_client_frame(Frame, St);
        error -> fail(0, 'ERROR_CODE_INVALID_ARGUMENT', <<"malformed frame">>, St)
    end;
handle_info({ssl_closed, Socket}, #st{socket = Socket} = St) ->
    {stop, normal, St};
handle_info({ssl_error, Socket, _Reason}, #st{socket = Socket} = St) ->
    {stop, normal, St};

%% ---- replies from the edge-agent ----------------------------------------------

handle_info({edge_reply, Corr, Reply}, #st{pending = Pending} = St) ->
    case maps:take(Corr, Pending) of
        {{Kind, ReqId}, Rest} -> on_edge_reply(Kind, ReqId, Reply, St#st{pending = Rest});
        error -> {noreply, St, timeout(St)}
    end;

%% ---- pushes and lifecycle -----------------------------------------------------

handle_info({push, Envelope}, #st{phase = authenticated} = St) ->
    send(#{request_id => 0, body => {delivery, #{envelope => Envelope}}}, St),
    {noreply, St, timeout(St)};
handle_info({push, _Envelope}, St) ->
    {noreply, St, timeout(St)};
handle_info(superseded, St) ->
    goodbye('ERROR_CODE_ALREADY_EXISTS', St),
    {stop, normal, St};
handle_info(timeout, St) ->
    goodbye('ERROR_CODE_UNAVAILABLE', St),
    {stop, normal, St};
handle_info(_Other, St) ->
    {noreply, St, timeout(St)}.

terminate(_Reason, #st{phase = authenticated, device_id = DeviceId}) ->
    gateway_edge:notify({device_disconnected, #{device_id => DeviceId}}),
    gateway_metrics:dec_connection();
terminate(_Reason, _St) ->
    gateway_metrics:dec_connection().

%% ---- client frames -------------------------------------------------------------

on_client_frame(#{request_id := ReqId} = Frame, St) ->
    Body = maps:get(body, Frame, undefined),
    gateway_metrics:inc_frame(in, type_of(Body)),
    ?with_span(<<"gateway.client_frame">>, #{},
               fun(_Ctx) -> dispatch(St#st.phase, ReqId, Body, Frame, St) end).

%% -- before authentication
dispatch(hello, ReqId, {hello, #{protocol_version := 'PROTOCOL_VERSION_1',
                                 username := User, device_id := Device}}, _Frame, St) ->
    case gateway_validate:username(User) andalso gateway_validate:uuid(Device) of
        true ->
            send(#{request_id => ReqId,
                   body => {hello, #{protocol_version => 'PROTOCOL_VERSION_1',
                                     node => list_to_binary(gateway_config:codename())}}}, St),
            ask_edge(begin_auth, ReqId, {auth_begin, #{username => User, device_id => Device}},
                     St#st{claimed_user = User, claimed_device = Device});
        false ->
            fail(ReqId, 'ERROR_CODE_INVALID_ARGUMENT', <<"invalid username or device id">>, St)
    end;
dispatch(hello, ReqId, {hello, _}, _Frame, St) ->
    fail(ReqId, 'ERROR_CODE_PROTOCOL_VERSION_UNSUPPORTED', <<"unsupported protocol version">>, St);
dispatch(hello, ReqId, {resume, #{session_token := Token, device_id := Device}}, _Frame, St) ->
    case gateway_validate:uuid(Device) of
        true ->
            ask_edge(resume, ReqId,
                     {resume_session, #{session_token => Token, device_id => Device}},
                     St#st{claimed_device = Device});
        false ->
            fail(ReqId, 'ERROR_CODE_INVALID_ARGUMENT', <<"invalid device id">>, St)
    end;
dispatch(hello, ReqId, {register_account, _}, _Frame, #st{registrations = N} = St) when N >= 3 ->
    fail(ReqId, 'ERROR_CODE_RATE_LIMITED', <<"too many sign ups on one connection">>, St);
dispatch(hello, ReqId, {register_account, _}, Frame, #st{registrations = N} = St) ->
    %% Registration happens before login: forward with no identity attached.
    ask_edge(forward, ReqId,
             {forward, #{user_id => <<>>, device_id => <<>>, frame => Frame}},
             St#st{registrations = N + 1});
dispatch(challenged, ReqId, {auth_response, #{challenge_id := Id, signature := Sig}}, _Frame, St) ->
    ask_edge(finish_auth, ReqId, {auth_finish, #{challenge_id => Id, signature => Sig}}, St);

%% -- after authentication
dispatch(authenticated, ReqId, {ping, _}, _Frame, St) ->
    send(#{request_id => ReqId, body => {pong, #{}}}, St),
    {noreply, St, timeout(St)};
dispatch(authenticated, ReqId, Body, Frame, #st{pending = Pending} = St) when Body =/= undefined ->
    case maps:size(Pending) >= gateway_config:max_inflight() of
        true ->
            send(error_frame(ReqId, 'ERROR_CODE_RATE_LIMITED', <<"too many requests in flight">>), St),
            {noreply, St, timeout(St)};
        false ->
            ask_edge(forward, ReqId,
                     {forward, #{user_id => St#st.user_id, device_id => St#st.device_id,
                                 frame => Frame}},
                     St)
    end;

%% -- anything else is a protocol violation
dispatch(authenticated, ReqId, undefined, _Frame, St) ->
    fail(ReqId, 'ERROR_CODE_INVALID_ARGUMENT', <<"empty frame">>, St);
dispatch(_Phase, ReqId, _Body, _Frame, St) ->
    fail(ReqId, 'ERROR_CODE_UNAUTHENTICATED', <<"unexpected frame for this session state">>, St).

%% ---- edge-agent replies ----------------------------------------------------------

on_edge_reply(_Kind, ReqId, unavailable, St) ->
    case St#st.phase of
        authenticated ->
            send(error_frame(ReqId, 'ERROR_CODE_UNAVAILABLE', <<"backend unavailable">>), St),
            {noreply, St, timeout(St)};
        _ ->
            fail(ReqId, 'ERROR_CODE_UNAVAILABLE', <<"backend unavailable">>, St)
    end;
on_edge_reply(begin_auth, ReqId, #{body := {auth_challenge, Challenge}}, St) ->
    send(#{request_id => ReqId, body => {auth_challenge, Challenge}}, St),
    St1 = St#st{phase = challenged},
    {noreply, St1, timeout(St1)};
on_edge_reply(Kind, ReqId, #{body := {auth_outcome, #{ok := true} = Outcome}}, St)
  when Kind =:= finish_auth; Kind =:= resume ->
    #{user_id := UserId, device_id := DeviceId} = Outcome,
    ok = gateway_registry:register_device(DeviceId),
    send(#{request_id => ReqId,
           body => {auth_result, #{session_token => maps:get(session_token, Outcome, <<>>),
                                   session_expires_at => maps:get(session_expires_at, Outcome, undefined),
                                   user_id => UserId}}}, St),
    gateway_edge:notify({device_connected, #{user_id => UserId, device_id => DeviceId}}),
    St1 = St#st{phase = authenticated, user_id = UserId, device_id = DeviceId},
    {noreply, St1, timeout(St1)};
on_edge_reply(_Kind, ReqId, #{body := {auth_outcome, _}}, St) ->
    fail(ReqId, 'ERROR_CODE_UNAUTHENTICATED', <<"authentication failed">>, St);
on_edge_reply(forward, ReqId, #{body := {response, Response}}, St) ->
    send(Response#{request_id => ReqId}, St),
    {noreply, St, timeout(St)};
on_edge_reply(Kind, ReqId, #{body := {error, #{code := Code, message := Message}}}, St) ->
    %% A failed forwarded request (e.g. username taken) never ends the session;
    %% a failed login step does.
    case St#st.phase =:= authenticated orelse Kind =:= forward of
        true ->
            send(error_frame(ReqId, Code, Message), St),
            {noreply, St, timeout(St)};
        false ->
            fail(ReqId, Code, Message, St)
    end;
on_edge_reply(_Kind, ReqId, _Other, St) ->
    fail(ReqId, 'ERROR_CODE_INTERNAL', <<"unexpected backend reply">>, St).

%% ---- helpers ---------------------------------------------------------------------

ask_edge(Kind, ReqId, Body, #st{pending = Pending} = St) ->
    case gateway_edge:request(self(), Body) of
        {ok, Corr} ->
            St1 = St#st{pending = Pending#{Corr => {Kind, ReqId}}},
            {noreply, St1, timeout(St1)};
        {error, unavailable} ->
            on_edge_reply(Kind, ReqId, unavailable, St)
    end.

send(Frame, #st{socket = Socket}) ->
    gateway_metrics:inc_frame(out, type_of(maps:get(body, Frame, undefined))),
    _ = ssl:send(Socket, gateway_proto:encode_server_frame(Frame)),
    ok.

error_frame(ReqId, Code, Message) ->
    #{request_id => ReqId, body => {error, #{code => Code, message => Message}}}.

%% Report the error, say goodbye, and close.
fail(ReqId, Code, Message, St) ->
    send(error_frame(ReqId, Code, Message), St),
    goodbye(Code, St),
    {stop, normal, St}.

goodbye(Code, St) ->
    send(#{request_id => 0, body => {goodbye, #{reason => Code}}}, St).

%% Unauthenticated clients get a short leash; authenticated ones may idle longer.
timeout(#st{phase = authenticated}) -> gateway_config:idle_timeout_ms();
timeout(_St) -> gateway_config:hello_timeout_ms().

type_of(undefined) -> none;
type_of(Body) -> element(1, Body).
