# Rules for this repository

A client for Minecraft Bedrock Edition (Windows): HUD modules, menu, chat and in-world drawing, running as plugins
inside the game. This file holds the rules every change must follow. Dated decisions and their reasons live in
[`docs/decisions.md`](docs/decisions.md); when a rule here and an entry there seem to disagree, ask before changing either.

## Principles

- **Fair play.** No feature gives an advantage over players without the client. No ESP, radar, reach display, aim help,
  auto-clicker, simulated input, movement or packet changes. Documented exceptions (see decisions): the Tab list shows
  names and faces from Minecraft's player list; hitboxes like Java's F3 + B.
- **No anti-cheat bypass.** No driver, no disguise, no hiding from detection, no decryption, no keys.
- **Nothing stored that isn't the user's own.** Inputs are only counted, never recorded. Chat messages are never stored.
  Data about other players is used only while it is on screen and never leaves the PC (see Privacy & Sync).
- **The chat sends only what the user typed and sent.** Nothing is sent automatically.
- **Every feature can be switched off on its own.** Interventions in the game beyond showing the HUD and the menu are
  off by default; new kinds of intervention need the owner's approval and an entry in `docs/decisions.md`.
- **Not found unambiguously means off.** Never guess, never reuse old addresses. When something breaks after a Bedrock
  update, only that feature turns off, and the menu says which feature runs and why not.
- **Everything only when started through the launcher.** HUD, resource pack, plugins and hooks exist only for that
  session; nothing autostarts and nothing stays behind after the game closes, apart from the user's settings. `--dev`
  is for development and installs nothing.

## Architecture

- **Plugins run inside the game** (`crates/plugin-*`) and may read game data and hook game functions. The client
  (`crates/mett-client`) decides what to show; the HUD plugin draws and reports input back. Without a heartbeat from the
  client, the plugins release everything.
- **Only the inject crate writes into another process** (load the core, start and stop plugins).
- **Entry points come from names readable in the running game** (class names, function signatures kept for profiling,
  component names, button ids), never from fixed addresses. Running numbers in names (`lambda_73`) don't count as names.
  Addresses are valid only for the running process and are never saved.
- **Version-dependent knowledge lives in `crates/compat` only:** patterns, offsets inside game objects, fixed paths from
  the game instance (`compat::paths`). Each is checked at every game start; what is found at the end of a path is still
  verified by name or shape.
- **Reading from outside** (`crates/gamemem`) is read-only and meant to shrink: new features read inside the game.
- **Unloading must be safe:** every hook can be removed without a race (no re-install while unloading, wait until no
  call is inside our code); if that's not possible, the plugin stays loaded.
- Development-only plugins live in `devtools/` and are never shipped.

## Privacy & Sync

- What may leave the PC: the user's own account, presence (online, client version, and their server only if they allow
  it), friends, own waypoints, own cosmetics, crash reports only when the user clicks "send".
- The client **never sends other players' ids** (XUIDs, names). Each user reports only themselves; the backend answers
  with the client users on the same server, and the client matches them locally against the player list.
- Chat, inputs and screenshots never leave the PC.

## Workflow

- Before every commit: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`. CI runs the same.
- Code, comments, docs, commit messages and these rules are in English. The UI is German and English.
- Commit messages: a short English summary line, may start with a fitting emoji.
- Before deploying into a game the owner is playing, ask first.
