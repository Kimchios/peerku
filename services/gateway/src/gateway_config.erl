%% @doc Runtime configuration, read from environment variables.
-module(gateway_config).

-export([codename/0, listen_port/0, metrics_port/0, tls_opts/0, edge_socket/0,
         max_frame_bytes/0, cluster_peers/0, hello_timeout_ms/0, idle_timeout_ms/0,
         max_inflight/0]).

-spec codename() -> string().
codename() -> env("NODE_CODENAME", "local").

-spec listen_port() -> inet:port_number().
listen_port() -> int_env("PEERKU_LISTEN_PORT", 7443).

-spec metrics_port() -> inet:port_number().
metrics_port() -> int_env("PEERKU_METRICS_PORT", 9100).

%% Path of the Unix socket served by the colocated edge-agent.
-spec edge_socket() -> string().
edge_socket() -> env("PEERKU_EDGE_SOCKET", "/run/peerku/edge.sock").

%% Must match `messages.max_frame_bytes` in config/limits.toml.
-spec max_frame_bytes() -> pos_integer().
max_frame_bytes() -> int_env("PEERKU_MAX_FRAME_BYTES", 73728).

-spec hello_timeout_ms() -> pos_integer().
hello_timeout_ms() -> int_env("PEERKU_HELLO_TIMEOUT_MS", 10000).

-spec idle_timeout_ms() -> pos_integer().
idle_timeout_ms() -> int_env("PEERKU_IDLE_TIMEOUT_MS", 120000).

%% Requests a single client may have outstanding at the same time.
-spec max_inflight() -> pos_integer().
max_inflight() -> int_env("PEERKU_MAX_INFLIGHT", 32).

%% TLS 1.3 only. Terminated here; see docs/protocol/wire-protocol.md.
-spec tls_opts() -> [ssl:tls_server_option() | gen_tcp:listen_option()].
tls_opts() ->
    [{port, listen_port()},
     {certfile, env("PEERKU_TLS_CERT", "/etc/peerku/tls/server.crt")},
     {keyfile, env("PEERKU_TLS_KEY", "/etc/peerku/tls/server.key")},
     {versions, ['tlsv1.3']},
     {reuseaddr, true},
     {nodelay, true}].

%% Comma separated node names, e.g. "gateway@droplet,gateway@borg".
-spec cluster_peers() -> [node()].
cluster_peers() ->
    [list_to_atom(string:trim(P))
     || P <- string:split(env("PEERKU_CLUSTER_PEERS", ""), ",", all),
        string:trim(P) =/= ""].

env(Name, Default) ->
    case os:getenv(Name) of
        false -> Default;
        "" -> Default;
        Value -> Value
    end.

int_env(Name, Default) ->
    list_to_integer(env(Name, integer_to_list(Default))).
