# What an editor does on Windows

Branch `feature/windows-shell`, 2026-12-25 (KST), 4 cores, 15 GB, Linux in a container.

Verdict: **PASS**

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings. The Windows programs build too |
| 2 | Rattle | n/a | `engine/src` and `app/src` are unchanged |
| 3 | Tests | PASS | 35 of the studio, 5 of them new: `copies_as_text`, `stands_on_what_is_under_it`, `pulls_at_a_value`, `flies_through_the_world`, `gamepads_play_any_game` |
| 4 | Fuzz | PASS | As before |
| 5 | Performance | PASS | All within their limits. "Where the time goes" below |
| 6 | Determinism | PASS | Nothing in the engine changed. A gamepad is keys |
| 7 | Games | PASS | All load without `warn` |
| 8 | Tables | PASS | No new names |
| 9 | Documents | PASS | `docs/STUDIO.md`, `docs/DESIGN.md` |
| 10 | Errors | PASS | Paste of something else, nothing under a thing, a file that isn't a game, deleting the open game: each says so and changes nothing |
| 11 | Picture | PASS | Under Wine: copy, paste, rename, pulling at a number, End, flying, going around, a dropped file, the file menu, the bin's question, a screen at 150% and back, the window's place after a restart, Esc, typing in a list, and a crash made on purpose |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | n/a | No proof and no engine source changed |

## New, next to Unity's and Unreal's editors

| They have | Here |
|---|---|
| Right button to look around, with WASD, Q, E, Shift and the wheel; Alt+left to go around | The same. Before, the right button went around the middle |
| Ctrl+C, X, V, A, F, O, N, F2, Esc | The same. The clipboard holds the lines of the game file, and only `spawn` is taken from it |
| End puts a thing on the ground (Unreal) | The same, by colliders |
| Numbers that change by pulling | The same, seen at once and written on release: one step in the list of changes |
| Files dropped from Explorer; "Show in Explorer" | `.rw` files are copied into `games`; also save as, copy the path, and the recycle bin |
| The window comes back where it was; each screen's own scaling | The same. A narrow window gets narrower buttons, where the last ones used to be cut off |
| Gamepads | Two, through XInput, also in exported games |
| A crash report | `crash.txt` in the settings folder, and a message that says where |

## Where the time goes

Measured to decide whether parts should be C++.

| Work | Time |
|---|---|
| A tick of the example games | under 0.02 ms |
| A tick with 4000 moving things | 4 to 7 ms of 16.7 |
| What the CPU prepares for a picture by the card | 0.6 to 1.7 ms |
| A picture of 480x270 by one core, without a card | 24 to 250 ms |

Built without overflow checks, with AVX2 and with whole-program optimization, about what C++ would get from the same code, ticks weren't faster and the CPU's pictures were about 20% faster. The runs differed by as much as 30%, so these are rough. Only drawing without a card is heavy, and a card does away with that.

## Found and fixed

- Undo and then at once a pull at a number would have panicked: the editor's copy of the file was empty until its next look.

## Not checked

- Real Windows, a real gamepad, two real screens.
- The blinking button on the taskbar: Wine has no taskbar here.
- Files dropped by a real Explorer: the message was sent by a test program.
