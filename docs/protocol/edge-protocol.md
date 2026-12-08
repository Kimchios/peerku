# Edge protocol (gateway to edge-agent)

Contract: [`proto/peerku/edge/v1/edge.proto`](../../proto/peerku/edge/v1/edge.proto).

The gateway handles connections; the edge-agent handles everything that needs the Rust services. They are separate processes on the same host, connected by a **Unix domain socket** (`PEERKU_EDGE_SOCKET`, default `/run/peerku/edge.sock`, mode `0660`). One persistent connection per gateway node, multiplexed by correlation id.

## Why a sidecar

Erlang has no first-class gRPC client with mTLS, pooling and retries that we want to depend on. The edge-agent keeps that code in Rust, next to the generated clients, and gives the gateway a trivial protocol it can speak with built-in `gen_tcp` and `{packet, 4}`. See [ADR 0004](../adr/0004-edge-agent-sidecar.md).

## Framing

Identical to the client protocol: `u32` big-endian length followed by one protobuf message. Gateway to edge-agent is `GatewayFrame`; edge-agent to gateway is `EdgeFrame`.

## Correlation

- The gateway picks `correlation_id` (1, 2, 3, ...) and the reply echoes it.
- `correlation_id = 0` marks fire-and-forget events (`DeviceConnected`, `DeviceDisconnected`) and unsolicited pushes from the edge-agent.
- `GatewayFrame.traceparent` carries the W3C trace context so one trace spans the gateway, the edge-agent and the gRPC services.

## Messages

| Gateway to edge | Edge to gateway | Backend call |
|---|---|---|
| `AuthBegin{username, device_id}` | `AuthChallengeIssued` | `identity.BeginAuth` |
| `AuthFinish{challenge_id, signature}` | `AuthOutcome` | `identity.FinishAuth` |
| `ResumeSession{token, device_id}` | `AuthOutcome` | `identity.ResumeSession` |
| `ForwardRequest{user_id, device_id, frame}` | `response` (a `ServerFrame`) | depends on the frame, see below |
| `DeviceConnected` | (push of queued messages) | `messaging.FetchPending` |
| `DeviceDisconnected` | none | none |
| none | `PushDelivery{device_id, envelope}` | produced after `SubmitMessage` and during mailbox drain |
| none | `Error{code, message}` | any failure |

`ForwardRequest` routing:

| Client frame | Calls |
|---|---|
| `SendMessage` | `conversations.ListMembers` (the sender and every recipient must be members), `identity.ListDevices` per recipient (every addressed device must be theirs), then `messaging.SubmitMessage` and a push per stored envelope |
| `AckMessages` | `messaging.Ack` |
| `UploadPrekeys` | `keys.UploadPrekeys` |
| `FetchPrekeyBundles` | `identity.ListDevices` (the identity keys), then `keys.FetchPrekeyBundles` with those devices |
| `OpenDirectConversation` | `identity.LookupUser`, then `conversations.GetOrCreateDirect` |
| `ListConversations` | `conversations.ListConversations`, then `identity.LookupUser` per member for the usernames |
| `DeleteAccount` | `identity.LookupUser` (the confirmation), `identity.ListDevices`, then per device `keys.DeleteDeviceKeys` and `messaging.PurgeDevice`, then `conversations.LeaveAll`, then `identity.DeleteAccount` last, so a failure part way leaves an account that can try again |
| `RegisterAccount` | `identity.RegisterAccount`; the one request forwarded before login, with empty ids |

Registration is the one request that arrives with empty `user_id` and `device_id`. The edge-agent always attaches the **authenticated** `user_id` and `device_id` from the `ForwardRequest`. Services never trust identities supplied inside the client's own frame.

## Failure behaviour

- If the edge-agent is down, `gateway_edge` reconnects with exponential backoff (0.5 s up to 15 s) and every in-flight request fails with `UNAVAILABLE`.
- A frame the edge-agent cannot decode closes the connection; the gateway reconnects.
- Pushes for devices that are not connected are dropped by the router. They are still in the Postgres mailbox.
