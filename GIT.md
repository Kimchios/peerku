# GIT.md - how the Peerku repo works

Binding. Checked 2026-11-26. The rules for commits and pull requests are in `CLAUDE.md` (Git and pull requests); this file is the machinery behind them. What `deploy.sh` does on the server is in `CONF.md`.

## Repository

| | |
| --- | --- |
| GitHub | `Kimchios/peerku`, public |
| Default branch | `main`, always what runs in production |
| Licence | AGPL-3.0 (`LICENSE`) |
| Deploys | `.github/workflows/pipeline.yml`, on every push to `main` that changes more than `.md` files |

* The owner's GitHub account is `Kimchios` (admin, the account `gh` is logged in with). Commits are authored as the local `git config user.name`.
* `TODO.md` and `TODO-CLAUDE.md` live in the checkout but are ignored by git (`.gitignore`), like Keroku's root files.

## Branches

* `main` is the only long lived branch.
* Work happens on short lived branches named in camelCase (`safetyNumbers`, `fixSeqRace`). A merged branch is deleted.
* When the checkout has someone else's uncommitted work, do not stash or switch over it: make a worktree from `origin/main` (`git worktree add -b <branch> /tmp/<name> origin/main`) and work there.

## Repository settings

Today the repo has GitHub's defaults: every merge method allowed, branches kept after merge, no ruleset, no `production` environment, no deploy secrets. The target settings below are owner tasks in `TODO.md`; until they are in place nothing deploys from GitHub and production is deployed by hand with `just deploy`.

Target:
* **Ruleset "protect main"**: pull request required (1 approving review, code owner review, stale approvals dismissed, every thread resolved), squash merge only, required status checks `check` and `label` with the branch up to date, linear history, force pushes and deletion blocked, bypass for the admin role through pull requests only.
* **Merges**: squash only, branches deleted on merge, auto merge off, wiki and projects off.
* **Environment `production`**: only `main` may use it; it holds the only secrets: `DEPLOY_SSH_KEY` (the private half of `~/.ssh/peerku_deploy` on the owner's Mac), `DEPLOY_KNOWN_HOSTS` (the server's host key line), `DEPLOY_HOST` (`peerku@51.77.41.94`).
* **Actions**: only GitHub's own actions and `erlef/setup-beam`, every one pinned to a full commit SHA. The workflow token defaults to read only.

## A change, start to finish

1. Branch from current `main`. Commit once per feature or fix with a short plain English message, no AI attribution.
2. Push only when the owner says so, then open a pull request with exactly the type labels that fit: bug, enhancement, documentation, dependencies, ci, security, chore, accessibility.
3. CI runs the checks and `label`. If `main` moved, update the branch (`gh pr update-branch <n>`).
4. The owner reviews and approves, or merges with the admin bypass.
5. Squash merge. The push to `main` runs the pipeline and deploys (below), unless the change is only `.md` files. Check production afterwards (`just e2e-prod`).
6. To undo a change, open a revert pull request. For an emergency, roll back on the server (`CONF.md`, Operations) and revert after.

## CI and CD

Every workflow pins actions to a full commit SHA with the version in a comment. Dependabot keeps them current.

| Workflow | Runs on | Jobs |
| --- | --- | --- |
| `pipeline.yml` | pull requests, pushes to `main` that change more than `.md` files, manual dispatch | `proto` (buf lint, buf format, and on pull requests buf breaking against the base), `rust` (rustfmt, clippy with warnings denied, `cargo test` with a Postgres 17 service so the database tests run), `gateway` (rebar3 compile, xref, eunit on the OTP in `.tool-versions`), `compose` (the local stack's Compose file validates), `check` (the required gate: green only when all four are), then on `main` only: `deploy` |
| `labels.yml` | pull request opened, edited labels, new pushes | `label`: fails without a type label |

* `deploy` runs in the `production` environment. It sends `<sha> <commit unix time> <sha256 of deploy/deploy.sh>` as the ssh command and `git archive` of the commit on stdin, with a key whose `authorized_keys` line is `restrict,command="/home/peerku/apps/deploy/deploy.sh"`: no shell, no forwarding, it can only run that script. The server builds the images from that source itself, so there is no registry. Only a failed connection (ssh exit 255) is retried. Exit 3 means the installed `deploy.sh` is not the commit's copy (install it, rerun); exit 4 means the commit is older than what runs.
* Network steps go through `scripts/retry.sh` (3 tries, 15 seconds apart). Tests and lint never retry.
* Concurrency: pull request runs cancel their older runs; runs on `main` never cancel, and deploys are serialized.
* `just deploy` does the same from the owner's Mac with the working tree (the owner's key has no forced command, so it sets `SSH_ORIGINAL_COMMAND` itself), stamped with the current time, so it is never refused as older.

## Dependabot

Weekly grouped updates for `cargo`, `github-actions` and `docker` (the Containerfiles' bases, pinned by digest), each with the `dependencies` label. The crypto crates (`ed25519-dalek`, `x25519-dalek`, `chacha20poly1305`, `hkdf`, `hmac`, `sha2`) are held on the versions `crates/e2ee` was written against: bump them by hand, with the e2ee tests. Quadlet images (Postgres, HAProxy, Prometheus, Grafana) are bumped by hand (`CONF.md`, Operations).

## Local setup

* `gh` is logged in as `Kimchios`.
* Toolchains: Rust from `rust-toolchain.toml`; Erlang, rebar3, buf and just from `.tool-versions`; `protoc` and Docker (Colima) from Homebrew. `docs/runbook/local-setup.md` has the steps.
