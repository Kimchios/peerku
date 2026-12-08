# conversations

Conversation membership. gRPC `peerku.conversations.v1.ConversationsService` on `:50053`, metrics on `:9103`.

- **Schema**: `conversations` (`conversations`, `members`, `direct_pairs`). Role: `conversations_svc`.
- Direct (1:1) conversations are unique per pair of users (`direct_pairs`, `user_lo < user_hi`).
- Groups share the same tables; `CreateGroup`, `AddMember` and `RemoveMember` are declared but not built.
- **Status**: direct conversations implemented, plus `LeaveAll` for account deletion; group RPCs return `NOT_IMPLEMENTED`.
- **Tests**: `tests/db.rs`: 20 concurrent opens from both sides making one conversation, membership isolation, leaving, bad input.
