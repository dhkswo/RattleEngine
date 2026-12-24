# Faster picture

Branch `feature/faster-picture`, 2026-12-25 (KST), 4 cores, 15 GB, Linux in a container.

Verdict: **PASS**

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings. The Windows programs build too |
| 2 | Rattle | PASS | Stage 0 builds it; `compare.sh` finds all replies equal, and `shot` of courtyard and workshop is the same file from both |
| 3 | Tests | PASS | 22 of the studio and 25 of the engine, 1 of them new |
| 4 | Fuzz | PASS | 60000 mutated commands |
| 5 | Performance | PASS | Below |
| 6 | Determinism | PASS | Replies and hashes of the state are the same |
| 7 | Games | PASS | All load without `warn` |
| 8 | Tables | PASS | No new state |
| 9 | Documents | PASS | `docs/DESIGN.md` |
| 10 | Errors | not needed | No new command |
| 11 | Picture | PASS | Under Wine, and one hash of 60 pictures of five scenes, which is the same as before |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | PASS | PROVED engine, PROVED custom; all 4 bugs refused |

## What changed

| Part | Before | Now |
|---|---|---|
| A ray from the camera | Tried every item | Tries those whose box shows in its tile of 8x8 pixels, and first what the pixel before met |
| A ray to the sun | Tried every item | Tries those over its cell, as seen from the sun, and first what shaded the pixel before |
| `hit_box` | Always three axes | Stops at the axis that rules a hit out |
| `isqrt` | Looked for its first bit in a loop | Counts leading zeros |

| ms for a picture of 480x270, one thread | Before | Now |
|---|---|---|
| courtyard | 37.1 | 15.7 |
| platformer | 20.8 | 10.2 |
| tag | 27.3 | 14.7 |
| workshop | 35.9 | 17.0 |
| 1000 bodies | 1184.1 | 40.0 |

In the gate, `shot` of 320x180: courtyard 8.5 ms (was 19.9), workshop 11.9 (was 27.1). In the editor under Wine, workshop at 60 a second is drawn 300 rows high instead of 175, and no picture was late with either.

## Found on the way

The test compares a sorted picture with one where every ray tries every item. A run of 12000 random scenes, before the commit, found one that differed: a camera that looks nearly straight up or down, or at a point right before it, had axes that weren't of length 1, so its picture was stretched too. `camera` now makes them so, which changes such pictures and no others. After that, 40000 scenes agreed, a fifth of them with such cameras. The test in the repository has 160.

## Not checked

- Real Windows.
- A speed is from this machine, where other work also runs; single numbers vary by about a quarter.
