%% @doc Readiness for HAProxy and Docker: 200 while the node can reach its edge-agent, 503 otherwise,
%% so a node that lost its edge-agent gets no new clients.
-module(gateway_health_handler).
-behaviour(cowboy_handler).

-export([init/2]).

init(Req0, State) ->
    {Status, Body} = case gateway_edge:connected() of
        true -> {200, <<"ok\n">>};
        false -> {503, <<"no edge-agent\n">>}
    end,
    Req = cowboy_req:reply(Status, #{<<"content-type">> => <<"text/plain">>}, Body, Req0),
    {ok, Req, State}.
