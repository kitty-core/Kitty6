# The settings file

`victory-settings.txt` in the repository's folder holds the settings a player chose: in the game with the F1
menu, or in a launcher. `scripts\play-foxhound.ps1` (and `scripts\kitty6.ps1`, which starts it) reads it at every
start and applies it over the scripts' own options. The file is the player's, so it is in `.gitignore` and never
committed. Deleting it (or RESET in the F1 menu) goes back to the scripts' options.

The F1 menu was ported from trustno1-coder/VIctory-NVIDIA (`crates/victory-gpu/src/host/menu.rs`), whose
`victory play` reads a file of the same name and format.

## Format

- Plain text, one setting a line: `NAME=value`. The menu writes CRLF line ends; LF is read as well.
- `NAME` is `VICTORY_...` or `K6_...`: capital letters, digits and `_`. Spaces around the name and the value are
  dropped. Lines with another name are left alone (kept when the menu saves) and not applied.
- A line whose first character that is not a space is `#` is a comment. A value never holds `#`.
- An empty value (`NAME=`) means "not set": the switch is removed for that start, or the launcher's own default
  is used. To unbind a key, write `NONE`, not an empty value.
- When a name is on several lines, the last one counts.
- The menu rewrites the comment block at the top of the file with a short description of this format, updates
  the lines it changed where they are, adds new ones at the end and keeps every other line as it was.

## Order at a start

1. The script's options (`-SeriesX`, `-Dlss`, `-FrameGen`, `-Fps`, `-Cap`, ...) give the defaults.
2. The file's `VICTORY_MENU_...` lines stand in for those options.
3. The file's other lines are set as environment variables over the switches the scripts set (an empty value
   removes one).
4. `-More @{...}` on the command line goes over everything, file included.

## The launcher's choices (`VICTORY_MENU_...`)

The script turns these into the layer's switches. At every start it also sets each of them to what the start
actually uses, so the menu shows the current choice.

| Name | Values | What the launcher does |
| --- | --- | --- |
| `VICTORY_MENU_CONSOLE` | `series-s`, `series-x` | `victory run --console <value>`. Kitty6's default is `series-s`. |
| `VICTORY_MENU_RES` | `1440`, `1080to1440`, `4k` | Series X only: `1440` sets `VICTORY_NATIVE_1440P=1`, `1080to1440` sets `VICTORY_RENDER_1080P=1`, `4k` neither. |
| `VICTORY_MENU_DLSS` | `off`, `dlaa`, `quality`, `balanced`, `performance`, `ultraperformance` | Not `off` and NVIDIA Streamline found: `VICTORY_DLSS=1`, `VICTORY_DLSS_MODE=<value>`, `VICTORY_STREAMLINE_DIR=<folder>`. Streamline missing: DLSS stays off and the script says so. |
| `VICTORY_MENU_FRAMEGEN` | `0`, `2` | `2` with DLSS on: `VICTORY_FRAMEGEN=1` (DLSS Frame Generation, two frames shown for each one rendered). Kitty6 makes 2x only, so any value above 1 counts as `2`. |
| `VICTORY_MENU_FPS` | `0`, `120`, `60`, `45`, `30` | `0`: no limit, `VICTORY_FRAME_INTERVAL_MS=0`. `30`: the title's own limit, no `VICTORY_FRAME_INTERVAL_MS`. Others: `VICTORY_FRAME_INTERVAL_MS=1000/<value>`. `VICTORY_FRAME_INTERVAL_US` is removed in every case. |

## Set by the launcher only

The launcher sets these at every start; the menu reads them and never saves them. Lines with these names in the
file are ignored.

| Name | Meaning |
| --- | --- |
| `VICTORY_MENU_FILE` | The settings file's full path. The menu saves there. |
| `VICTORY_MENU_PLAY` | The script SAVE AND RESTART starts again (`scripts\kitty6.ps1` or `scripts\play-foxhound.ps1`). |
| `VICTORY_MENU_ARGS` | Its arguments, as PowerShell text after `& '<script>'`. |
| `K6_STREAMLINE_FOUND` | `1` when NVIDIA Streamline was found, else `0`: the menu says whether DLSS can run. |

SAVE AND RESTART saves the file, then starts
`powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "Start-Sleep 3; & '<VICTORY_MENU_PLAY>' <VICTORY_MENU_ARGS>"`
in a new console window and ends the running game. Without `VICTORY_MENU_PLAY` the menu saves and asks the player
to start the game again. A launcher of its own (for example a GUI) can set `VICTORY_MENU_PLAY` and
`VICTORY_MENU_ARGS` to have itself started instead.

## Mouse and keyboard

| Name | Values | Meaning |
| --- | --- | --- |
| `VICTORY_MNK` | `0`, `1` (or empty) | Mouse and keyboard controls. On unless `0`. Off: the old stand-in pad (WASD, IJKL camera, Z/C triggers). |
| `K6_MOUSE_SENSITIVITY` | a number, `0.135` by default | Right stick deflection per pixel the mouse moves in 8 ms. |
| `K6_MOUSE_INVERT_Y` | `1` or empty | Mouse up looks down. |
| `K6_BIND_<BUTTON>` | keys, comma separated | The keys that press a pad button or push a stick (list below). Empty: the default. `NONE`: no key. |
| `VICTORY_MNK_BINDINGS` | a file path | ItsMK1's `bindings.ini` format (`RT = Mouse1`, `Sensitivity = 0.135`), read under the `K6_BIND_...` lines. |
| `VICTORY_ONE_PAD` | `0` or empty | Empty: keyboard and every pad drive one pad. `0`: each pad is its own, the keyboard only while none is connected. |
| `VICTORY_MOUSE_CAPTURE` | `1` or empty | The game gets a mouse device of its own and the mouse no longer turns the right stick (untested with this title). |
| `VICTORY_IME_ENGLISH` | `1` or empty | The window switches to the US English keyboard layout while it has the focus. |

`<BUTTON>` is one of `MOVE_UP`, `MOVE_DOWN`, `MOVE_LEFT`, `MOVE_RIGHT` (left stick), `RT`, `LT`, `A`, `B`, `X`, `Y`,
`LB`, `RB`, `LS`, `RS` (stick clicks), `MENU`, `VIEW`, `DPAD_UP`, `DPAD_DOWN`, `DPAD_LEFT`, `DPAD_RIGHT`. The mouse
always turns the right stick.

A key is a letter `A`-`Z`, a digit `0`-`9`, `Mouse1` (left), `Mouse2` (right), `Mouse3` (middle), `Mouse4`,
`Mouse5`, `Space`, `Shift`, `Ctrl`, `Alt`, `Tab`, `Enter`, `Esc`, `Backspace`, `Up`, `Down`, `Left`, `Right`,
`F2`-`F12` except `F3`, or a Windows virtual key code such as `0xA2`. Case does not matter. Letters are keys by
their place on a US keyboard (`W` is the key above `S` on every layout).

The defaults:

```
K6_BIND_MOVE_UP=W
K6_BIND_MOVE_DOWN=S
K6_BIND_MOVE_LEFT=A
K6_BIND_MOVE_RIGHT=D
K6_BIND_RT=Mouse1
K6_BIND_LT=Mouse2
K6_BIND_A=Shift,Enter
K6_BIND_B=R,Backspace
K6_BIND_X=Space
K6_BIND_Y=F
K6_BIND_LB=Tab
K6_BIND_RB=Q
K6_BIND_LS=Ctrl
K6_BIND_RS=Mouse3,C
K6_BIND_MENU=Esc,P
K6_BIND_VIEW=V
K6_BIND_DPAD_UP=Up
K6_BIND_DPAD_DOWN=Down
K6_BIND_DPAD_LEFT=Left
K6_BIND_DPAD_RIGHT=Right,E
```

F1 (the menu) and F3 (the stats panel) are never given to the game while the menu is open, and the keys held when
the menu closes reach the game only after they are let go.

## Picture and window

| Name | Values | Meaning |
| --- | --- | --- |
| `VICTORY_FULLSCREEN` | `1`, `stretch` or empty | Borderless fullscreen: `1` keeps the picture's shape (black bars), `stretch` fills the screen. |
| `VICTORY_PANEL` | `0`, `1` | The F3 stats panel shown from the start (diagnostics builds; Kitty6's default is `1`). Changes at once. |
| `VICTORY_DLSS_PRESET` | empty, `k`, `j`, `l`, `m`, `e`, `f` | The DLSS model. Empty: NVIDIA's default for the mode. |

## The layer's switches in the menu

These are the switches `scripts\play-foxhound.ps1` sets; the menu offers them with the values below. Any other
`VICTORY_...` or `K6_...` switch may be written to the file by hand or by a launcher and is applied the same way.
Every switch is described in a comment where the code reads it.

| Name | Values in the menu |
| --- | --- |
| `VICTORY_AMBIENT` | `0.8`, `1`, `0.5`, empty (off) |
| `VICTORY_AMBIENT_AIR` | `1.5`, `1`, `2`, empty (no cap) |
| `VICTORY_AMBIENT_SPECULAR` | `1`, empty (off) |
| `VICTORY_EARLY_DEPTH` | `1`, empty (off) |
| `VICTORY_LEAVE_OUT` | `02384a60fda6f2d0,731a39171b568298` (the decal heap's defragmentation and the heat haze left out), empty (run) |
| `VICTORY_WC_NO_BACK` | `1`, empty (off) |
| `VICTORY_SOFT_VIEWS` | `copies`, empty (off) |
| `VICTORY_TEXTURE_NO_WAIT` | `1`, empty (off) |
| `VICTORY_THIN` | `1`, empty (off) |
| `VICTORY_JOIN_PARTS` | `8`, empty (1) |
| `VICTORY_RELAY` | `2`, `1`, `0` |
| `VICTORY_CARD_STEPS` | `2`, `1`, `0` |
| `VICTORY_INDIRECT_BATCH` | `2`, `1`, `0` |
| `VICTORY_HELPER_PRIORITY` | `1`, empty (off) |
| `K6_MAX_STEP_MS` | `125`, `66`, empty (the title's own 1/15 s) |

Changing a switch that changes shader translation makes the next start translate again (half a minute when
little changed). The input, window, panel and frame rate settings do not.

## An example

```
# Kitty6 settings (docs/settings-file.md): NAME=value lines, '#' starts a comment line.
VICTORY_MENU_CONSOLE=series-s
VICTORY_MENU_DLSS=quality
VICTORY_MENU_FRAMEGEN=2
VICTORY_MENU_FPS=0
K6_MOUSE_SENSITIVITY=0.2
K6_BIND_LB=Tab,G
VICTORY_FULLSCREEN=1
```
