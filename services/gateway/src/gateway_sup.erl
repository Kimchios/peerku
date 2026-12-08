%% @doc Top-level supervisor.
%%
%% Start order matters: the `pg` scope and the edge-agent link must be up
%% before the TLS listener accepts clients.
-module(gateway_sup).
-behaviour(supervisor).

-export([start_link/0, init/1]).

start_link() ->
    supervisor:start_link({local, ?MODULE}, ?MODULE, []).

init([]) ->
    Children = [
        #{id => pg, start => {pg, start_link, [gateway_registry:scope()]}},
        #{id => gateway_edge, start => {gateway_edge, start_link, []}},
        #{id => gateway_cluster, start => {gateway_cluster, start_link, []}},
        gateway_metrics:http_child_spec(),
        gateway_listener:child_spec()
    ],
    {ok, {#{strategy => one_for_one, intensity => 10, period => 10}, Children}}.
