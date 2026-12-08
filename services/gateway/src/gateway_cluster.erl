%% @doc Keeps this node connected to its configured peers.
%% Node names come from PEERKU_CLUSTER_PEERS (e.g. gateway@droplet).
-module(gateway_cluster).
-behaviour(gen_server).

-export([start_link/0]).
-export([init/1, handle_call/3, handle_cast/2, handle_info/2]).

-define(INTERVAL_MS, 5000).

start_link() ->
    gen_server:start_link({local, ?MODULE}, ?MODULE, [], []).

init([]) ->
    self() ! connect,
    {ok, gateway_config:cluster_peers()}.

handle_info(connect, Peers) ->
    [net_kernel:connect_node(Peer) || Peer <- Peers, Peer =/= node(), not lists:member(Peer, nodes())],
    erlang:send_after(?INTERVAL_MS, self(), connect),
    {noreply, Peers};
handle_info(_Other, Peers) ->
    {noreply, Peers}.

handle_call(_Req, _From, Peers) -> {reply, ok, Peers}.
handle_cast(_Msg, Peers) -> {noreply, Peers}.
