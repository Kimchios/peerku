%% @doc The public TLS listener (TLS 1.3 over TCP, {packet, 4} framing).
-module(gateway_listener).

-export([child_spec/0]).

-spec child_spec() -> supervisor:child_spec().
child_spec() ->
    ranch:child_spec(
        gateway_tls,
        ranch_ssl,
        #{socket_opts => gateway_config:tls_opts(),
          num_acceptors => 100,
          max_connections => 100000},
        gateway_conn,
        #{}).
