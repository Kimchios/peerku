%% @doc Delivers a pushed envelope to whichever connection holds a device,
%% on this node or any other node in the cluster.
%%
%% Durability is not this module's job: the message is already stored in the
%% Postgres mailbox by the messaging service. A miss here just means the
%% device is offline and will drain its mailbox when it reconnects.
-module(gateway_router).

-export([deliver/2]).

-spec deliver(binary(), map()) -> delivered | offline.
deliver(DeviceId, Envelope) ->
    case gateway_registry:lookup(DeviceId) of
        [] ->
            offline;
        Pids ->
            [Pid ! {push, Envelope} || Pid <- Pids],
            gateway_metrics:inc_push(local_or_remote(Pids)),
            delivered
    end.

local_or_remote(Pids) ->
    case lists:any(fun(P) -> node(P) =/= node() end, Pids) of
        true -> remote;
        false -> local
    end.
