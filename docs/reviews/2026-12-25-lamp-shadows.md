# Shadows of lamps

Branch `feature/lamp-shadows`, 2026-12-25 (KST), 4 cores, 15 GB, Linux in a container.

Verdict: **PASS**

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings. The Windows programs build too |
| 2 | Rattle | PASS | Stage 0 builds it; `compare.sh` finds all replies equal |
| 3 | Tests | PASS | 27 of the studio, 28 of the engine; `light` now looks behind a thing that stands before a lamp |
| 4 | Fuzz | PASS | 60000 mutated commands |
| 5 | Performance | PASS | All within their limits; a picture with lamps takes longer, see below |
| 6 | Determinism | PASS | Only pictures change. `examples/pictures` prints the same hash as before, since those scenes have no lamps |
| 7 | Games | PASS | All load without `warn` |
| 8 | Tables | PASS | No new names; the text of `light` says what throws a shadow |
| 9 | Documents | PASS | `AGENTS.md`, `docs/DESIGN.md` |
| 10 | Errors | PASS | No new ones |
| 11 | Picture | PASS | Shadows by the CPU and by the card were compared by eye in `lantern.rw` and a scene with one lamp |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | PASS | PROVED engine, PROVED custom; all 4 bugs refused |

## What changed

A lamp's light stops at what stands in it. Before, it shone through walls. The lamp's own entity throws no shadow in its light, so a lamp may sit inside its bulb. `world shadows=0` turns these off along with the sun's.

- CPU: each lamp lists the things within its reach once a picture; a point asks only that list.
- Card: six maps of 256 texels around each lamp, as Unity, Unreal and Godot do for point lights. A lamp whose light is out of view gets none.

## Performance

`shot` of 480x270 in `lantern.rw` with three lamps: 145 ms before, 215 to 230 ms now. Games without lamps cost what they did.

## Not checked

- A real graphics card. Sixteen lamps with 96 maps in one view may be slow on a weak one.
