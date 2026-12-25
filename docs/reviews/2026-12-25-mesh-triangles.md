# Mesh triangles

Branch `feature/mesh-triangles`, 2026-12-25 (KST), 4 cores, Linux in a container.

Verdict: **OPEN**. Checks 2 and 13 need Rattle's compiler, which this machine doesn't have. The rest passes.

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings |
| 2 | Rattle | not run | `tools/rattle-build.sh`, then `tools/compare.sh` |
| 3 | Tests | PASS | 26 of the studio and 26 of the engine, 1 of them new |
| 4 | Fuzz | PASS | 60000 mutated commands |
| 5 | Performance | PASS | Below |
| 6 | Determinism | PASS | |
| 7 | Games | PASS | All load without `warn` |
| 8 | Tables | PASS | No new state |
| 9 | Documents | not needed | `mesh` now does what they say |
| 10 | Errors | not needed | No new way to fail |
| 11 | Picture | PASS | The spike of `games/platformer.rw`, before and after |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | not run | `tools/prove.sh --custom examples/Custom`, `tools/prove.sh --refuses` |

## What was wrong

`hit_mesh` had the signs of `u` and `v` reversed, so a ray through the inside of a triangle was a miss. Meshes showed as shards or not at all. Only the picture changes: a mesh collides as its box.

The new test `meshes` draws a cube of triangles and a box of the same size from eight sides. The pictures have to be equal. It fails without the fix.

## Performance

`shot` of 320x180, ms: courtyard 11.2 to 12.2 (11.3 without the change), workshop 14.9 to 15.5 (15.3 without). Neither has a mesh. Other runs of the same code, while the machine was busier, took up to 16.7 and 23.9.

## Not checked

- 2 and 13, above.
- Real Windows.
- How long a picture with many meshes takes.
