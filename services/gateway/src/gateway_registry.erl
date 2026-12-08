%% @doc Cluster-wide map from device id to connection process, built on `pg`.
%%
%% `pg` replicates group membership across all connected Erlang nodes, so any
%% gateway node can find the node that holds a given device's connection.
-module(gateway_registry).

-export([scope/0, register_device/1, lookup/1]).

-spec scope() -> atom().
scope() -> peerku.

%% Registers the calling process as the connection for a device. Any older
%% connection for the same device is told to step aside first.
-spec register_device(binary()) -> ok.
register_device(DeviceId) ->
    Group = group(DeviceId),
    [Old ! superseded || Old <- pg:get_members(scope(), Group), Old =/= self()],
    pg:join(scope(), Group, self()).

-spec lookup(binary()) -> [pid()].
lookup(DeviceId) ->
    pg:get_members(scope(), group(DeviceId)).

group(DeviceId) -> {device, DeviceId}.
