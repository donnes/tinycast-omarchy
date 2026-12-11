# Tinycast for Omarchy

An Omarchy shell plugin (`donnes.tinycast`) that replaces the Omarchy menu with a Tinycast-style
launcher. The UI is QML running inside omarchy-shell, with logic in plain JS (`Results.js`,
`Markdown.js`) and a Rust helper in `core/`, which each user's machine builds on first start.
It's listed in the Omarchy plugin marketplace. Linux with Omarchy 4.5+ only.

## Non-negotiables

1. **The user's setup stays theirs.** Tinycast changes no Hyprland file until the user records a
   hotkey, and removing the plugin brings back the stock menu. Its own state lives in
   `~/.config/tinycast/config.toml` and `~/.local/state/tinycast/`.
2. **Nothing leaves the machine unless a search or the user's own setting asks for it.** No
   account, no telemetry. Stock quotes are fetched only when a search asks for one, and exchange
   rates are cached for 12 hours. The Weather and Stocks widgets are off until the user places
   them, then fetch while the launcher is open (cached 30 and 5 minutes). Every other widget
   reads local data, except Now Playing album art, which loads from the URL the player provides
   while the launcher is open. The one background request is a daily `git ls-remote` against the
   plugin's own origin, to show "Update available".
3. **One process, keyboard first.** Everything runs inside omarchy-shell plus the `core` helper,
   never a second Quickshell process. Every action works from the keyboard.

## How we build

Go after big ideas with small, plain systems. Existing complexity isn't a reason to keep it, and
impressive architecture isn't a reason to add it. Find the constraint that actually matters and
build the least that makes the right behavior obvious. Think before cutting, and keep the scope
to what was asked.

Treat these as defaults. When one gets in the way of the task, say which and why, and wait for a
yes before working around it.

## Glossary

- **you**: the agent reading this file.
- **user**: the person running Tinycast on their Omarchy desktop.
- **core**: the Rust helper in `core/`, started through `scripts/core`.
- **marketplace**: plugins.omarchy.org, built from `omacom/omarchy-plugin-marketplace`.

## Sharp edges

1. **The installed plugin is live.** `scripts/dev-install` overwrites
   `~/.config/omarchy/plugins/donnes.tinycast` and restarts the shell the user is working in.
   Run it only when the task is to see the change on the desktop.
2. **Killing by pattern.** Never use `pkill -f` or `killall` on the shell or `tinycast-core`. The
   user runs the same processes. Restart with `omarchy restart shell`.
3. **The marketplace shows a reviewed commit, not main.** New commits on main show as "Update
   unverified" until a marketplace maintainer approves an update request. See Publishing.
4. **The marketplace scans every file in the repo.** Its security baseline flags `git clone`,
   `git fetch`, `git pull`, `curl` and `wget` anywhere, `scripts/` included, as remote source
   execution. Every finding needs a maintainer to accept it. Read GitHub through `gh api` instead.

## Layout

- Root `*.qml`, `*.js`: the plugin. `manifest.json` declares the entry points (`Tinycast.qml`,
  `BarWidget.qml`).
- `core/`: the Rust helper. Holds no UI code; QML talks to it through `core/src/protocol.rs`.
- `scripts/`: shell helpers the plugin calls at runtime, plus `dev-install` and
  `marketplace-update`.
- `tests/`: Node tests for the JS modules.
- `preview.jpg`: the marketplace listing image. The marketplace picks a root `preview.png` over
  it, so don't add one. README images live in `docs/`.

## Running

```sh
scripts/dev-install   # copy this checkout over the installed plugin and restart the shell
```

## Verifying

```sh
node --test tests/
cargo test --manifest-path core/Cargo.toml
omarchy plugin validate .
```

Run `omarchy plugin validate .` whenever `manifest.json` or a root entry point changes. The
marketplace rejects updates that fail it.

## Publishing

After every push to main, run `scripts/marketplace-update`. It files a `[Verify]` request in
`omacom/omarchy-plugin-marketplace` for main on GitHub, or points our open request at the new
commit, through your local `gh` login. Check that `gh auth status` shows `donnes` first. A
maintainer still has to approve each request, so report the issue link and that the listing,
preview included, changes only after approval.

## Pull requests

- Conventional commit titles in plain language, such as `feat: add quicklink import`.
- The body states the problem, then the fix, then how it was verified.
