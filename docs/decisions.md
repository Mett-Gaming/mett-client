# Decisions

Dated decisions of the owner, newest first. Each entry states what was decided, why, and how far it reaches. The rules
in [`AGENTS.md`](../AGENTS.md) build on these.

## 2026-12-11: Serious product; English; client open, backend closed
- **Decision:** The project leaves its joke origin ("Mett") behind: new name, own launcher (built on Strata) with
  Microsoft login, a backend on the owner's server, sync of cosmetics, friends/status and waypoints, cosmetics for sale
  later. Code, docs, commits and rules are in English; the UI stays German and English. The client source becomes
  public, the backend stays private. Repositories move from GitHub (`Mett-Gaming`) to `code.moddingforge.com`.
- **Why:** Trust from players, servers and virus scanners; contributors; one place for CI and hosting.
- **Scope:** Whole project; see the roadmap plan.

## 2026-12-11: Java XP bar textures for the loading bar
- **Decision:** `assets/minecraft/experience_bar_background.png` and `experience_bar_progress.png` from Minecraft: Java
  Edition 26.3 are shipped and drawn over the XP bar as a loading bar, the fill tinted in the client's accent colour.
- **Why:** The bar must look exactly like the game's.
- **Scope:** Only these two textures. To be replaced by own artwork or loading from the installation before a public,
  commercial release.

## 2026-12-10: Hitboxes like Java (F3 + B)
- **Decision:** Exception to "no data of other players": boxes around entities and items nearby, using the game's real
  collision boxes (`AABBShapeComponent`), with eye height and look direction for players, drawn with Minecraft's
  renderer and hidden behind blocks.
- **Why:** Java parity; the vanilla Java client has it.
- **Scope:** Only while playing, switchable (F3 + B or menu). No names, no distances, no radar, nothing visible or
  highlighted through walls; nothing stored.

## 2026-12-10: Drawing inside the game's renderer
- **Decision:** World lines (chunk borders, hitboxes) are drawn through Minecraft's own renderer: a vtable hook on
  `InGamePlayScreen::render` and a detour on `LevelRenderer::renderLevel`, written and removed only on the render
  thread.
- **Why:** Real occlusion and no lag behind the camera; the Direct3D depth-copy approach failed.
- **Scope:** Hooks only while chunk borders or hitboxes are on.

## 2026-12-09: Plugins may read game data and hook game functions; fixed paths allowed
- **Decision:** Plugins may read game data inside the game and hook game functions, so the client becomes as fast as
  others. From the game instance, fixed offsets may lead to a module's data (`compat::paths`), determined per game
  version; what is found at the end is still checked by name or shape.
- **Why:** Searching the whole game memory from outside took tens of seconds after entering a world.
- **Scope:** Entry points still come from names or patterns in `compat`; a broken path only disables its module.

## 2026-11-25: Plugins always loaded when started through the launcher
- **Decision:** `hud`, `chat`, `chatui` and `zoom` are always loaded when the client is started through the launcher and
  only switched on and off there. Switched off, they change nothing in the game.
- **Why:** Switching features must be instant and must not inject on demand.
- **Scope:** These four plugins.

## 2026-11-25: Glyph sheets in the client's chat
- **Decision:** Glyph sheets (`font/glyph_XX`) that Minecraft already has unpacked in memory for display may be shown in
  the client's chat.
- **Why:** Server symbols must appear in the chat like in the game.
- **Scope:** Only these, only in memory, never on disk, no redistribution, no keys, nothing decrypted.

## 2026-11-25: Tab list with names and faces
- **Decision:** Exception to "no data of other players": while the Tab key is held, the Tab menu shows names and faces
  (8 × 8 pixels from the skin) from Minecraft's player list.
- **Why:** Java parity.
- **Scope:** Only that, only while the key is held, only in memory, nothing stored.

## 2026-11-25: Everything inside the game, no overlay
- **Decision:** Display, menu and chat run as plugins inside the game; the old overlay window is gone.
- **Why:** Overlays lag behind the game and break with exclusive fullscreen and capture tools.
- **Scope:** Whole client. History in [`archive/nativ.md`](archive/nativ.md).

## 2026-11-25: The client's own chat
- **Decision:** A chat of its own (receive, send, hide the vanilla chat) as an extra intervention in the game, at the
  owner's explicit request; it is not bound by the earlier limit on the number of hooks.
- **Why:** Java-style chat with history.
- **Scope:** Sends only what the user typed; messages are not stored.
