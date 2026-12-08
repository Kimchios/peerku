%% @doc OTP application entry point.
-module(gateway_app).
-behaviour(application).

-export([start/2, stop/1]).

start(_Type, _Args) ->
    ok = gateway_metrics:init(),
    logger:info("gateway starting, node=~ts codename=~ts",
                [node(), gateway_config:codename()]),
    gateway_sup:start_link().

stop(_State) ->
    ok.
