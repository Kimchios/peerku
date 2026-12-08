# peerku (client)

The terminal client. See [docs/client.md](../../docs/client.md) for usage.

| File | Role |
|---|---|
| `main.rs` | CLI: `tui` (default), `register`, `say`, `listen`, `whoami` |
| `core.rs` | Registration, login, session setup, send and receive. No UI code |
| `net.rs` | TLS 1.3 connection, framing, request/response matching |
| `store.rs` | The on-disk profile (`state.json`, mode 0600) |
| `tui.rs` | ratatui interface |
| [`crates/e2ee`](../../crates/e2ee) | X3DH + Double Ratchet |
