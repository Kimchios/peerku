# 0015. Trust on first use, safety numbers, and loud key changes

Status: accepted

## Context

The server hands out identity keys. A compromised or malicious server could hand out its own key and sit in the middle of a conversation; the threat model says the server can't prevent that, so the clients have to detect it.

## Decision

* The client trusts the first identity key it sees for each of a contact's devices and remembers it.
* A different key for a known device, or a new device for a contact whose keys we already had, is announced in the conversation as a warning line, and a verified contact loses their verification and shows the changed mark.
* `/verify <user>` shows a 60 digit safety number computed like Signal's numeric fingerprints: per side, SHA-512 over a version, the sorted identity keys and the username, iterated 5200 times, 30 digits kept; the two halves sorted so both people see the same number. `/verified` records the comparison.

## Consequences

* A man in the middle from the very first message is only caught by comparing safety numbers; that is stated in the client guide and the threat model.
* Usernames are part of the number, so a deleted and re-registered name never inherits anyone's verification.
* Multi-device later changes the number whenever a contact adds a device, which is intended: the new device is a new key to trust.
