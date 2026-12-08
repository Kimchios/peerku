%% @doc Prometheus metrics and the /metrics + /healthz HTTP endpoint.
-module(gateway_metrics).

-export([init/0, http_child_spec/0, inc_connection/0, dec_connection/0,
         inc_frame/2, inc_push/1, observe_edge/1]).

-define(CONNECTIONS, peerku_gateway_connections).
-define(FRAMES, peerku_gateway_frames_total).
-define(PUSHES, peerku_gateway_pushes_total).
-define(EDGE_SECONDS, peerku_gateway_edge_request_seconds).

-spec init() -> ok.
init() ->
    prometheus_gauge:declare([{name, ?CONNECTIONS},
                              {help, "Currently open client connections."}]),
    prometheus_counter:declare([{name, ?FRAMES}, {labels, [direction, type]},
                                {help, "Frames exchanged with clients."}]),
    prometheus_counter:declare([{name, ?PUSHES}, {labels, [route]},
                                {help, "Envelopes pushed to connected devices."}]),
    prometheus_histogram:declare([{name, ?EDGE_SECONDS},
                                  {buckets, [0.001, 0.005, 0.01, 0.05, 0.1, 0.5, 1, 5]},
                                  {help, "Latency of requests to the edge-agent."}]),
    ok.

-spec http_child_spec() -> supervisor:child_spec().
http_child_spec() ->
    Dispatch = cowboy_router:compile([{'_', [
        {"/metrics/[:registry]", prometheus_cowboy2_handler, []},
        {"/healthz", gateway_health_handler, []}
    ]}]),
    #{id => gateway_metrics_http,
      start => {cowboy, start_clear,
                [gateway_metrics_http,
                 [{port, gateway_config:metrics_port()}],
                 #{env => #{dispatch => Dispatch}}]},
      type => supervisor}.

inc_connection() -> prometheus_gauge:inc(?CONNECTIONS).
dec_connection() -> prometheus_gauge:dec(?CONNECTIONS).
inc_frame(Direction, Type) -> prometheus_counter:inc(?FRAMES, [Direction, Type]).
inc_push(Route) -> prometheus_counter:inc(?PUSHES, [Route]).
observe_edge(Seconds) -> prometheus_histogram:observe(?EDGE_SECONDS, Seconds).
