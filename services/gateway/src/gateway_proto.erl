%% @doc Thin wrappers over the gpb-generated codecs (wire_pb, edge_pb).
%% Frame *lengths* are handled by the socket option {packet, 4}; these
%% functions only deal with the protobuf payload.
-module(gateway_proto).

-export([decode_client_frame/1, encode_server_frame/1,
         encode_gateway_frame/1, decode_edge_frame/1]).

-spec decode_client_frame(binary()) -> {ok, map()} | error.
decode_client_frame(Bin) ->
    try {ok, wire_pb:decode_msg(Bin, 'peerku.wire.v1.ClientFrame')}
    catch _:_ -> error
    end.

-spec encode_server_frame(map()) -> binary().
encode_server_frame(Frame) ->
    wire_pb:encode_msg(Frame, 'peerku.wire.v1.ServerFrame').

-spec encode_gateway_frame(map()) -> binary().
encode_gateway_frame(Frame) ->
    edge_pb:encode_msg(Frame, 'peerku.edge.v1.GatewayFrame').

-spec decode_edge_frame(binary()) -> {ok, map()} | error.
decode_edge_frame(Bin) ->
    try {ok, edge_pb:decode_msg(Bin, 'peerku.edge.v1.EdgeFrame')}
    catch _:_ -> error
    end.
