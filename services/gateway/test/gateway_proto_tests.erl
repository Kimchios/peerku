-module(gateway_proto_tests).
-include_lib("eunit/include/eunit.hrl").

client_frame_roundtrip_test() ->
    Frame = #{request_id => 7,
              body => {hello, #{protocol_version => 'PROTOCOL_VERSION_1',
                                username => <<"alex_01">>,
                                device_id => <<"6f9619ff-8b86-4011-b42d-00c04fc964ff">>,
                                client_agent => <<"test">>}}},
    Bin = wire_pb:encode_msg(Frame, 'peerku.wire.v1.ClientFrame'),
    {ok, Decoded} = gateway_proto:decode_client_frame(Bin),
    ?assertEqual(7, maps:get(request_id, Decoded)),
    ?assertMatch({hello, #{username := <<"alex_01">>}}, maps:get(body, Decoded)).

garbage_is_rejected_test() ->
    ?assertEqual(error, gateway_proto:decode_client_frame(<<255, 255, 255, 255>>)).

gateway_frame_encodes_test() ->
    Bin = gateway_proto:encode_gateway_frame(
            #{correlation_id => 1, traceparent => <<>>,
              body => {device_connected, #{user_id => <<"u">>, device_id => <<"d">>}}}),
    ?assert(is_binary(Bin)).

username_validation_test_() ->
    [?_assert(gateway_validate:username(<<"alex_01">>)),
     ?_assertNot(gateway_validate:username(<<"Al">>)),
     ?_assertNot(gateway_validate:username(<<"has space">>)),
     ?_assertNot(gateway_validate:username(binary:copy(<<"a">>, 33))),
     ?_assertNot(gateway_validate:username(undefined))].

uuid_validation_test_() ->
    [?_assert(gateway_validate:uuid(<<"6f9619ff-8b86-4011-b42d-00c04fc964ff">>)),
     ?_assertNot(gateway_validate:uuid(<<"not-a-uuid">>)),
     ?_assertNot(gateway_validate:uuid(123))].
