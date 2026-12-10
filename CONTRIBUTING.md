# Contributing

TrayPulse Toolkit stays small on purpose: smallest binary, lowest memory, near-zero
idle CPU. Before a bigger change, open a feature request so we can agree on it
first. The code rules are in [AGENTS.md](AGENTS.md).

## Set up

Install what [README.md → Build](README.md#build) lists: Git, Rust and the GNU
or MSVC toolchain. The pinned Rust version brings `rustfmt` and `clippy`.

```powershell
cargo build --release
```

Turn on the pre-commit hook once per clone. It runs the formatting and lint
checks CI runs:

```powershell
git config core.hooksPath .githooks
```

## Change something

1. Branch from `main`.
2. Open a pull request. Its title follows Conventional Commits with one
   scope, for example `fix(app): redraw the CPU icon after sleep`. Types:
   `feat`, `fix`, `perf`, `revert` (in the release notes), `chore` for
   dependency updates, `docs`, `test`, `refactor`, `build`, `ci`. Scopes:
   `app`, `installer`, `store`, `repo`. A check refuses any other title.
3. CI must pass. The pull request is squash-merged: its title becomes the
   commit subject and its description the commit body.

Do not edit [CHANGELOG.md](CHANGELOG.md) or the version: releases write them.

## Releasing

Maintainers only. A release pull request stays open with the next version and
its changelog, worked out from the commit titles. Merging it builds and
publishes the GitHub release with all its files. A published release cannot
be changed: fix a broken one with a new version.

In the Microsoft Store the app is called **TrayPulse Toolkit**, a name that
leaves room for more tools than CPU and memory. Each release is sent to the
Store when the `PARTNER_CENTER_*` secrets are set in the `release`
environment.
