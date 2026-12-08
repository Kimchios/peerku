%% @doc Client side of the Unix-socket link to the colocated edge-agent.
%%
%% Requests are asynchronous: `request/2' returns a correlation id at once and
%% the reply arrives later as `{edge_reply, CorrId, EdgeFrame | unavailable}'
%% in the requesting process. Unsolicited `push' frames are handed to
%% gateway_router. Protocol: docs/protocol/edge-protocol.md.
-module(gateway_edge).
-behaviour(gen_server).

-export([start_link/0, request/2, notify/1, connected/0]).
-export([init/1, handle_call/3, handle_cast/2, handle_info/2]).

-include_lib("kernel/include/logger.hrl").

-record(st, {sock, next = 1, pending = #{}, backoff = 500}).

-define(MAX_BACKOFF_MS, 15000).

start_link() ->
    gen_server:start_link({local, ?MODULE}, ?MODULE, [], []).

%% @doc Sends `Body' (a oneof tuple such as `{auth_begin, #{...}}') to the
%% edge-agent on behalf of `Owner'.
-spec request(pid(), {atom(), map()}) -> {ok, pos_integer()} | {error, unavailable}.
request(Owner, Body) ->
    gen_server:call(?MODULE, {request, Owner, Body, traceparent()}).

%% @doc Fire-and-forget event (no reply expected).
-spec notify({atom(), map()}) -> ok.
notify(Body) ->
    gen_server:cast(?MODULE, {notify, Body, traceparent()}).

%% @doc Whether the link to the edge-agent is up; /healthz answers with it.
-spec connected() -> boolean().
connected() ->
    try gen_server:call(?MODULE, connected, 1000)
    catch exit:_ -> false
    end.

%% ---- gen_server -----------------------------------------------------------

init([]) ->
    self() ! connect,
    {ok, #st{}}.

handle_call({request, _Owner, _Body, _Tp}, _From, #st{sock = undefined} = St) ->
    {reply, {error, unavailable}, St};
handle_call({request, Owner, Body, Tp}, _From, #st{sock = Sock, next = Corr, pending = P} = St) ->
    case send(Sock, Corr, Body, Tp) of
        ok ->
            {reply, {ok, Corr},
             St#st{next = Corr + 1, pending = P#{Corr => {Owner, erlang:monotonic_time()}}}};
        {error, _} ->
            {reply, {error, unavailable}, St}
    end;
handle_call(connected, _From, #st{sock = Sock} = St) ->
    {reply, Sock =/= undefined, St};
handle_call(_Req, _From, St) ->
    {reply, {error, unknown_call}, St}.

handle_cast({notify, _Body, _Tp}, #st{sock = undefined} = St) ->
    {noreply, St};
handle_cast({notify, Body, Tp}, #st{sock = Sock} = St) ->
    _ = send(Sock, 0, Body, Tp),
    {noreply, St};
handle_cast(_Msg, St) ->
    {noreply, St}.

handle_info(connect, #st{backoff = Backoff} = St) ->
    Path = gateway_config:edge_socket(),
    Opts = [binary, {packet, 4}, {packet_size, gateway_config:max_frame_bytes()},
            {active, once}],
    case gen_tcp:connect({local, Path}, 0, Opts) of
        {ok, Sock} ->
            ?LOG_INFO("connected to edge-agent at ~ts", [Path]),
            {noreply, St#st{sock = Sock, backoff = 500}};
        {error, Reason} ->
            ?LOG_WARNING("edge-agent unavailable at ~ts: ~p", [Path, Reason]),
            erlang:send_after(Backoff, self(), connect),
            {noreply, St#st{backoff = min(Backoff * 2, ?MAX_BACKOFF_MS)}}
    end;
handle_info({tcp, Sock, Data}, #st{sock = Sock} = St) ->
    ok = inet:setopts(Sock, [{active, once}]),
    case gateway_proto:decode_edge_frame(Data) of
        {ok, Frame} -> {noreply, on_frame(Frame, St)};
        error ->
            ?LOG_ERROR("undecodable frame from edge-agent; dropping link"),
            gen_tcp:close(Sock),
            {noreply, link_lost(St)}
    end;
handle_info({tcp_closed, Sock}, #st{sock = Sock} = St) ->
    ?LOG_WARNING("edge-agent link closed"),
    {noreply, link_lost(St)};
handle_info({tcp_error, Sock, Reason}, #st{sock = Sock} = St) ->
    ?LOG_WARNING("edge-agent link error: ~p", [Reason]),
    gen_tcp:close(Sock),
    {noreply, link_lost(St)};
handle_info(_Other, St) ->
    {noreply, St}.

%% ---- internals ---------------------------------------------------------------

send(Sock, Corr, Body, Tp) ->
    Frame = #{correlation_id => Corr, traceparent => Tp, body => Body},
    gen_tcp:send(Sock, gateway_proto:encode_gateway_frame(Frame)).

on_frame(#{body := {push, #{device_id := DeviceId, envelope := Envelope}}}, St) ->
    _ = gateway_router:deliver(DeviceId, Envelope),
    St;
on_frame(#{correlation_id := Corr} = Frame, #st{pending = P} = St) ->
    case maps:take(Corr, P) of
        {{Owner, Started}, P2} ->
            Elapsed = erlang:monotonic_time() - Started,
            gateway_metrics:observe_edge(erlang:convert_time_unit(Elapsed, native, microsecond) / 1.0e6),
            Owner ! {edge_reply, Corr, Frame},
            St#st{pending = P2};
        error ->
            St
    end;
on_frame(_Frame, St) ->
    St.

%% Fail every in-flight request, then keep retrying in the background.
link_lost(#st{pending = P} = St) ->
    [Owner ! {edge_reply, Corr, unavailable} || Corr := {Owner, _} <- P],
    self() ! connect,
    St#st{sock = undefined, pending = #{}}.

traceparent() ->
    try
        Headers = otel_propagator_text_map:inject([]),
        proplists:get_value(<<"traceparent">>, Headers, <<>>)
    catch _:_ -> <<>>
    end.
