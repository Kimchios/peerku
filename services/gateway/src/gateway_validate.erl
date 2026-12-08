%% @doc Cheap syntactic checks done at the edge, before anything is forwarded.
%% The backend services remain the authority on every rule.
-module(gateway_validate).

-export([username/1, uuid/1]).

-spec username(term()) -> boolean().
username(Name) when is_binary(Name) ->
    re:run(Name, <<"^[a-z0-9_]{3,32}$">>, [{capture, none}]) =:= match;
username(_) ->
    false.

-spec uuid(term()) -> boolean().
uuid(Id) when is_binary(Id) ->
    re:run(Id, <<"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$">>,
           [{capture, none}]) =:= match;
uuid(_) ->
    false.
