# Design System: Peerku

This file is binding, like `CLAUDE.md`, for anything a person sees: the terminal client, the error and status lines the server sends it, the diagrams in `docs/` and the Grafana dashboard. Every value here is the value in the code; if the two disagree, one of them is wrong: fix it in the same change. The tests in `clients/peerku/src/theme.rs` fail when a value in the token block below no longer matches `theme.rs`, the Mermaid theme line of a diagram, or the dashboard. Never change a value here or in the code without asking, and change both together or neither.

## Overview

**Seal on ink.** Peerku lives in the reader's own terminal, on their own background, in their own font. It never paints the background, never picks a font and never fights the theme they chose. Vermilion (#D9482B), the red of a hanko seal, is the only colour Peerku brings: the badge in the top bar, the input's frame, the selected chat and your own name. Everything else is the terminal's foreground or one muted grey.

The interface is calm and exact. One screen, three regions, nothing that moves unless something happened. A message arrives, it appears; a send finishes, a mark appears beside it. No spinners, no splash screen, no banner announcing that the chat is encrypted on every line. We don't sell cryptography; we sell a conversation nobody else can read.

Key characteristics, each specified below:
* The terminal's own background and foreground; Peerku adds one brand colour, one muted grey and three status colours.
* One frame (the input), one rule (the chat list's edge), no boxes around anything else.
* Every state visible in text first and colour second, so it reads in a monochrome terminal.
* A fixed glyph set (below); everything else is plain keyboard characters.
* Nothing animates. Redraws are instant.

## Colours

The terminal's colours carry the interface; the brand carries all of Peerku's colour. Status colours (success, warning, danger) only ever mean a status. Code reads the constants in `clients/peerku/src/theme.rs`, never a literal colour or a terminal palette name like `Color::Green`.

### Tokens

The block below is binding and the one place the values live: prose elsewhere names the token, never the hex. `tui` is checked against the constants of the same name in `theme.rs` (`accent-fill` is `ACCENT_FILL`), `mermaid` against the first line of every Mermaid diagram in `docs/` and the README, `grafana` against `infra/observability/grafana/dashboards/peerku-overview.json`. Contrast is computed against #0E0E10, a typical dark terminal background; comments give the role and the ratio.

```yaml
tokens:
  tui:
    accent: "#d9482b"       # Brand: the input frame and focus, 4.5:1 on #0e0e10
    accent-fill: "#c73f24"  # brand fill: the top bar badge and the selected chat row, same hue, 5.0:1 under on-accent
    accent-ink: "#e2715b"   # brand text: your own name, unread counts, the username prompt, 6.2:1
    on-accent: "#ffffff"    # label on accent-fill
    muted: "#9a9a9a"        # times, hints, the footer, sending and sent marks, 6.9:1
    rule: "#3a3a3f"         # the chat list's edge and day rules; decoration only, never text
    success: "#3ecf8e"      # connected dot and the verified mark, 9.7:1
    warning: "#f7b750"      # identity key changed, unverified contact, 10.9:1
    danger: "#ff6b6b"       # errors, not sent, 6.9:1
  mermaid:
    primaryColor: "#FBE4DE"       # node fill, a vermilion tint
    primaryBorderColor: "#D9482B" # node edge, 3.5:1 on the tint
    primaryTextColor: "#1B1B1F"   # node text, 14.1:1 on the tint
    lineColor: "#4A4A52"          # edges, 8.2:1 on paper
    secondaryColor: "#FAF7F2"     # paper
    tertiaryColor: "#FAF7F2"
  grafana:
    fixedColor: "#D9482B"         # the brand series on the overview dashboard
```

### Named rules

**The One Light Rule.** The only chromatic colour Peerku adds is the brand. Exceptions: status colours (only ever a status). No second brand colour, no lighter or darker variant used as its own colour: `accent-fill` and `accent-ink` are the same hue moved in lightness for contrast, nothing else. Greys stay at zero chroma.

**The Lightness-Only Rule.** When a colour fails contrast, move its lightness on the same hue and saturation (that is how `accent-fill` and `accent-ink` were made from `accent`). If only a hue shift would pass, leave it and flag it.

**Contrast.** Text 4.5:1 against the surface it sits on; the input frame and focus marks 3:1. Compute it, never trust a name or a comment.

**The Own Background Rule.** Peerku never sets a background colour except on `accent-fill` cells (the badge, the selected chat). The terminal's background, foreground and font are the reader's.

**The Monochrome Rule.** Every state reads without colour: a failed send says "not sent", a changed key says so in words, the connection state is a word next to its dot. Colour only repeats what the text already says.

## Typography

There is one face: the reader's terminal font. Peerku uses exactly three text styles, never italic, underline or blink.

| Style | How | Used for |
| --- | --- | --- |
| Regular | the terminal foreground | message text, chat names, input |
| Strong | bold | names in front of a message, the badge, the selected chat, the registration headline |
| Muted | `muted`, regular | times, day rules, hints, the footer, delivery marks |

**The Plain Label Rule.** Labels, hints, dates and names use sentence case at normal spacing. Never uppercase for emphasis, never letter spacing to look technical. Usernames are always shown as written, with an `@` in the chat list and the input title, without it in front of a message.

## Glyphs

The only characters outside a normal keyboard Peerku draws, each with one meaning. Copy never uses any other.

| Glyph | Means |
| --- | --- |
| `●` (success) | connected |
| `○` (muted) | offline or connecting |
| `✓` (muted) | sent: the server stored it |
| `✓` (success), after a name | verified contact |
| `!` (warning), after a name | identity key changed since you verified |
| `▸` (accent-ink) | the username prompt |
| `─`, `│`, `┌ ┐ └ ┘` | the input frame, the chat list edge, day rules |

## Layout

One screen, rows from the top:

| Region | Height | Content |
| --- | --- | --- |
| Top bar | 1 row | the badge (` peerku `, bold, on-accent on accent-fill), two spaces, `@you`, two spaces, the connection dot and its word in muted (`connected to atlas`, `connecting`, `offline`) |
| Body | the rest | the chat list (26 columns, a `rule` edge on its right) beside the conversation, 1 column of inset on both sides of the conversation |
| Input | 3 rows | the frame in `accent`, its title ` message @name ` or ` command ` when no chat is open, the text at the frame's first inner cell, the cursor after it |
| Footer | 1 row | the key hints in muted (`Tab next chat, /dm <user> new chat, /verify <user> safety number, /help more, Ctrl-C quit`, 88 columns), or a notice (below) |

* Nothing is ever wider than the terminal. At 60 columns the layout still holds: the conversation shrinks, the chat list never does.
* **The chat list**: title ` chats ` in muted on the edge row, one row per conversation sorted by name: `@name`, then ` (3)` in accent-ink bold while there are unread messages, then the verified or changed mark. The open chat is one full row of `accent-fill` with the name bold in `on-accent`.
* **The conversation**: newest at the bottom, scrolled by PgUp and PgDn in steps of 8 rows. A day rule (`── Thu 26 Nov ──`, muted) before the first message of each day. A message is `HH:MM name: text`: the time muted, the name bold (yours as `you` in accent-ink, theirs in the foreground), the text regular. Wrapped lines indent to the text's start. A sent message ends in a muted `✓`; one being sent in muted ` sending`; one that failed in danger ` not sent`.
* **Empty states** say what to do next and nothing else (Copywriting, Bad and good).

### Notices
The footer turns into one notice for 8 seconds, then the hints come back: errors in `danger`, everything else in `muted`. One notice at a time; a newer one replaces it. A notice is one sentence that says what happened and what to do, never a code or a stack.

### Registration
The first run shows one centred column, 64 columns wide (the rule line is 62), 9 rows tall: the badge, a blank row, "Welcome. Pick a username to create your account.", the rule line in muted ("3 to 32 characters: a-z, 0-9 and _. You can't change it later."), a blank row, the prompt (`username ▸ ` in accent-ink, then the input), a blank row, then either "creating your account" in muted or the last error in danger. Nothing else is drawn.

### Safety numbers
`/verify <user>` replaces the conversation with the comparison until Esc: the heading "Safety number with @name" in bold, one muted line ("Compare it with @name in person or on a call you trust. If every digit matches, nobody is in the middle."), a blank row, the 60 digits as 12 groups of 5 in 3 rows of 4 groups, a blank row, then "Type /verified when they match." in muted, or "Verified on 26 Nov 2026." in success once marked. When a contact's identity key changes, the conversation gets one warning line in place ("@name's safety number changed. Verify it again before you trust new messages.") and their verified mark becomes the changed mark until verified again.

## Keys and commands

| Key | Does |
| --- | --- |
| Enter | send the line, or run it when it starts with `/` |
| Tab, Shift-Tab, Ctrl-N, Ctrl-P | next or previous chat |
| PgUp, PgDn | scroll the conversation |
| Esc | clear the input; close the safety number view |
| Ctrl-U | clear the input |
| Ctrl-C, Ctrl-Q | quit |

Commands: `/dm <user>`, `/verify <user>`, `/verified`, `/help`, `/quit`. Unknown commands get one notice naming `/help`. Commands never change shape with state: `/verify` without a chat open asks for a name.

## Motion

None. The screen redraws only when something changed or once every 250ms for the reconnect clock. No spinner, no typing animation, no fade. A reconnect shows as the dot and its word changing, and a notice.

## States

**Keep states in step.** Connected, connecting, offline; sending, sent, not sent; verified, unverified, changed. Each has one word and at most one glyph, the same everywhere it appears (top bar, chat list, conversation, headless output). Search for the word when changing one.

## Headless output

`peerku listen` prints one line per message: `name: text`, both through `sanitize`. `register`, `say`, `whoami` and `delete-account` print one line saying what happened. Errors go to stderr as `error: <sentence>`, and a changed safety number as `warning: <sentence>`. No colour, no glyphs, so the output pipes cleanly.

## Diagrams in docs

Mermaid, with the theme line built from the `mermaid` tokens as the first line of every diagram, exactly:

```
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#FBE4DE','primaryBorderColor':'#D9482B','primaryTextColor':'#1B1B1F','lineColor':'#4A4A52','secondaryColor':'#FAF7F2','tertiaryColor':'#FAF7F2'}}}%%
```

Labels in sentence case, component names as they appear in the code (`gateway`, `edge-agent`, `identity`). Plain ASCII drawings are fine in code blocks where Mermaid would be heavier than the picture.

## Grafana

One dashboard, Peerku overview, provisioned from `infra/observability/grafana/dashboards/`. The first panel's series is `fixedColor`; the rest use Grafana's classic palette by series name. Panel titles in sentence case, units always set, no gauges or pie charts.

## Do and don't

* **Do** say what happened in the user's terms: "bob can't receive messages yet: they haven't opened Peerku since signing up."
* **Do** keep a person's own words exactly as they sent them, after `sanitize`.
* **Do** make the safe thing the default: a changed key is announced, never silently accepted.
* **Don't** dim meaningful text; use `muted` only for times, hints and marks.
* **Don't** add a confirmation for anything that can be undone.
* **Don't** show internals: no ids, error codes, gRPC status names or node addresses in the client.

# Copywriting

Binding, and the source of truth for copy everywhere: the client, server error messages a person can see, the README, the docs (`CLAUDE.md` and `PRODUCT.md` point here). The voice of Peerku is direct, calm and exact. We sell private conversations in the terminal, with your IP kept from the people you talk to and nothing to sign up with. We do not flex basics. We assume the reader is technical, impatient and smart, and reads the code.

## The golden rules
1. **Sell the result, not the mechanism.** "Only you and bob can read this" beats "X25519 and ChaCha20-Poly1305". Name the protocol where a technical reader looks for it (docs, ADRs), never in a headline.
2. **No table stakes flexes.** TLS, "encrypted in transit", open source and a dark terminal are baseline. Never a selling point on their own.
3. **Never overclaim.** The E2EE implementation is not audited: never "military grade", "unbreakable", "audited" or "as secure as Signal". The server sees metadata: never "anonymous", "untraceable" or "zero knowledge". Groups, multi-device and P2P are not built: never imply them.
4. **No fake simplicity.** Losing your state file loses your account. Say so plainly where it matters; never hide a real cost behind "just".
5. **Punctuation is absolute.** A missing comma or a broken sentence destroys trust. Read it aloud.
6. **Accuracy is non negotiable.** Every number comes from the code or `config/limits.toml`: 30 days, 64 KiB, 3 to 32 characters. No invented numbers, nothing unbuilt.
7. **Sound like a person who knows this inside out.** Full, relaxed sentences the way someone who runs their own servers would say it in chat. No clipped fragments, no chains of short sentences, no "Label: thing" lists in prose.
8. **Don't overexplain.** Say what matters once and stop.
9. **Errors say what to do next.** "Can't reach the server. Retrying in 4s." beats "Error: connection refused".
10. **No internals in user facing copy**: no gRPC, status codes, edge-agent, mailbox rows, Postgres, node addresses.
11. **No stacks of adjectives, no rule of three in prose, no filler transitions.** No emoji, no em or en dashes, no middle dots.

## Banned words and phrases
* **Words:** quiet, delve, testament, beacon, tapestry, landscape, realm, dynamic, foster, furthermore, moreover, additionally, revolutionary, seamless, next-generation, cutting-edge, military-grade, bulletproof, unbreakable, unhackable, untraceable, anonymous, zero-knowledge, "in conclusion".
* **Phrases:** your privacy matters, we take security seriously, peace of mind, full control, take back control, on your terms, as secure as Signal, bank-level encryption, nobody can ever read, completely private, that's the whole setup.

## Bad and good

1. **README hero.** Bad: "Peerku is a revolutionary, military-grade secure messenger that keeps your privacy safe." (Banned words, overclaims, says nothing concrete.) Good: "End-to-end encrypted chat in your terminal. Your messages are encrypted on your machine, the server only carries them, and the people you talk to never see your IP." (What it is, what the server can't do, the one thing that makes server mode worth it.)
2. **Registration.** Bad: "Create your secure anonymous account in seconds!" (Not anonymous: the server knows your username and who you talk to.) Good: "Welcome. Pick a username to create your account." with "3 to 32 characters: a-z, 0-9 and _. You can't change it later." (The one decision, its rules, its cost.)
3. **Empty chat list.** Bad: "No conversations found." (Says nothing about what to do.) Good: "No chats yet. Type /dm <username> to start one."
4. **Peer without keys.** Bad: "Error: no prekey bundles for user." (Internals.) Good: "bob can't receive messages yet: they haven't opened Peerku since signing up."
5. **Failed send.** Bad: "Send failed (UNAVAILABLE)." Good: the message stays with " not sent" and the notice reads "Not sent: can't reach the server. It will reconnect on its own; send it again then."
6. **Safety numbers.** Bad: "Verify fingerprints to prevent MITM attacks." (Jargon, scares without helping.) Good: "Compare it with @bob in person or on a call you trust. If every digit matches, nobody is in the middle."
7. **Key change.** Bad: "WARNING: IDENTITY KEY MISMATCH DETECTED". Good: "@bob's safety number changed. Verify it again before you trust new messages." (Calm, says what happened and the next step.)
8. **Docs on storage.** Bad: "Your data is safe with us." (Vague, and the point is that it isn't with us.) Good: "Your history and keys live only in your profile file. The server deletes each message the moment your device confirms it, or after 30 days."
9. **Server error to a client.** Bad: "internal error: sqlx::Error::PoolTimedOut". Good: "internal error" in the client, the full error in the server log. A rejected request names the rule: "usernames are 3 to 32 characters of a-z, 0-9 and _".
10. **Changelog or commit.** Bad: "Implemented robust and seamless safety number verification functionality." Good: "safety numbers in the client".
