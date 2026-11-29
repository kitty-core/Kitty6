# The in-game overlay (F1 settings, F4 trainer)

One window drawn with egui over the game's picture, on the swap chain's back
buffer just before Present (`crates/victory-overlay`). `K6_OVERLAY=0` turns it
off.

## Keys

| Key | What |
| --- | --- |
| F4 | open/close the trainer |
| F1 | open/close the settings |
| Pause/Break | freeze the frame (20 s at most; again resumes) |
| Up/Down, PgUp/PgDn, Home/End | pick a row |
| Left/Right (Shift: bigger steps) | change the value |
| Enter (Space with an empty search) | run / toggle / start a key binding |
| typing | search every trainer feature; Backspace edits, Esc clears |
| `*`, Insert, Ctrl+D | favourite (also the star with the mouse) |
| Tab / Shift+Tab | next/previous category (settings: section) |
| Delete | key binding back to its default |
| Esc | cancel / clear search / close |
| Mouse | hover picks, click runs, arrows step, right-click steps back, wheel scrolls |
| Pad | hold View+Menu to open/close; D-pad/stick, A run, B back, LB/RB category, X favourite |

While it is open the game gets no keyboard, mouse or pad input and the mouse
is free; DLSS Frame Generation makes no frames while it shows (no smearing).
Every act shows a notice top right and in the status line, or says why it did
nothing.

## Settings (F1)

Rows for the launcher's choices (console, DLSS mode and preset, frame
generation, fullscreen, frame rate limit, mouse sensitivity/invert, key
bindings `K6_BIND_*`, F3 panel, English input). Rows marked RESTART apply at
the next start. **Save** writes `victory-settings.txt` (docs/settings-file.md);
**Save and restart** writes it, shows "Saved. Restarting the game..." and
starts `scripts\kitty6.ps1` again with the same options (`VICTORY_MENU_PLAY`,
`VICTORY_MENU_ARGS`, set by the launcher) before this run ends.

## Trainer (F4) and ScriptHook VI

Overlay-only items work without anything else: cutscene skip (holds a key),
frame freeze/step, frame cap, F3 panel, renderer mods, log level, UI scale,
favourites and saved spots (`kitty6-trainer.txt` beside the settings file).

Everything that changes the game world (player, vehicles, world, teleport,
camera) calls the title's natives through ScriptHook VI's exported ABI
(`shvi_get_api`); its code is not part of Kitty6 and is not committed. To use
it, put `shvi_core.dll` in a `shvi` folder beside the game and name it in
`VICTORY_LOAD_DLLS` (`;`-separated paths), for example
`VICTORY_LOAD_DLLS=C:\Users\fern\Downloads\gta6\shvi\shvi_core.dll`. Without
it those rows show N/A with the reason ("needs ScriptHook VI: not loaded").
Native names are from NativeDB (CC BY 4.0). Spawning, weapons and money stay
unavailable: they need more than the natives' ABI gives safely.

## Testing

`VICTORY_KEYS` / `VICTORY_KEYS_FILE` also reach the overlay: key names include
F1-F12, Space, PageUp, PageDown, Home, End, Insert, Delete, Shift and Pause, so
`VICTORY_KEYS='28:Enter,34:Enter,60:F4'` opens the trainer in a run.
