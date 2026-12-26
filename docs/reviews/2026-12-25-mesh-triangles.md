# Mesh triangles

Branch `feature/mesh-triangles`, 2026-12-25 (KST), 4 cores, Linux in a container.

Verdict: **PASS** in round 2, at the end. Round 1: **OPEN**. Checks 2 and 13 need Rattle's compiler, which this machine doesn't have. The rest passes.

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

# Round 2, on the main of 2026-12-26

Branch `claude/project-thread-cq87p3`, which holds `feature/mesh-triangles` and main `34d1eaf`. 2026-12-26 (KST), 4 cores, Linux in a container.

Verdict: **PASS**

Main had the same fix since `1fadea4` (feature/light, a day earlier), so the merge changes no line of `engine/src`. What it adds is the test `meshes`.

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings |
| 2 | Rattle | n/a | `engine/src` and `app/src` are the same as main's |
| 3 | Tests | PASS | 37 of the studio and 33 of the engine, 1 of them new |
| 4 | Fuzz | PASS | 60000 mutated commands |
| 5 | Performance | PASS | Below |
| 6 | Determinism | PASS | |
| 7 | Games | PASS | All 5 load without `warn` |
| 8 | Tables | n/a | No new state or names |
| 9 | Documents | n/a | Nothing that they describe changed |
| 10 | Errors | n/a | No new way to fail |
| 11 | Picture | PASS | The spike of `games/platformer.rw` is a whole pyramid |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | n/a | No proof and no engine source changed |

## Found and fixed

- The test failed on main. Bounced light, which came after round 1, treats the inside of a box and of a mesh differently (`inside` in `render.rt`), so the pictures were up to 7 of 255 apart in brightness, with no holes. With `indirect=0` all eight are equal in every pixel, so the test now turns bounced light off.
- Is it worth having next to `meshes_are_drawn`, which looks at one pixel? Bugs put into `hit_mesh`: the old signs and an unchecked edge fail both tests. A gap along an edge, and a triangle that reaches past its third edge, fail only `meshes`. Neither test notices when the farthest triangle wins instead of the nearest, because a cube shows only one triangle on each ray.

## Performance

| Case, ms | Limit | Now |
|---|---|---|
| Tick, 100 bodies | 1 | 0.050 |
| Tick, 1000 bodies | 16 | 1.595 |
| Tick, courtyard | 1 | 0.011 |
| `shot` 320x180, courtyard | 250 | 30.6 |
| `look`, courtyard | 10 | 2.0 |
| Load 4000 things | 1000 | 33 |
| Save and load, 1000 bodies | 10 | 0.111 |
| `shot` 320x180, workshop | 250 | 51.8 |
| Texture 128 | 100 | 1.2 |
| Sound of 1 s | 100 | 19.2 |
| Tune of 32 steps | 500 | 16.4 |

As the daily round of the same day measured them. Many meshes, open since round 1: 40 `shot`s of 320x180 with 100 cubes take 1.9 s as boxes and 2.8 s as meshes of 12 triangles, about 48 and 69 ms each, with the start of the engine included.

## Not checked

- Real Windows, and the picture of the graphics card: neither changed.
- A concave mesh, where the nearest of several triangles matters.
- Meshes of many triangles.
