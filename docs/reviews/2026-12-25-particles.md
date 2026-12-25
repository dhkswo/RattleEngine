# Particles

Branch `feature/particles`, 2026-12-25 (KST), 4 cores, 15 GB, Linux in a container.

Verdict: **PASS**

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings. The Windows programs build too |
| 2 | Rattle | PASS | Stage 0 builds it; `compare.sh` finds all replies equal, and pictures with solid and soft particles are the same byte for byte |
| 3 | Tests | PASS | 28 of the studio, 30 of the engine; new: `effects`, `soft_particles_hide_a_part`, `an_asset_made_further_down_moves_up` |
| 4 | Fuzz | PASS | 60000 mutated commands, now with effects |
| 5 | Performance | PASS | All within their limits, see below |
| 6 | Determinism | PASS | A dump taken in the middle of an effect gives the same dump and picture again |
| 7 | Games | PASS | All load without `warn`; `lantern.rw` has a fire, smoke and sparks |
| 8 | Tables | PASS | `effect`, `fx`, `burst`, `fxage`, `fxshown` are in `schema.rt` |
| 9 | Documents | PASS | `AGENTS.md`, `docs/DESIGN.md`, `docs/STUDIO.md` |
| 10 | Errors | PASS | Counts, spans, names, division by 0 and too much work are refused, tested |
| 11 | Picture | PASS | `lantern.rw`, a fog around the camera, and a flat view: CPU and card differ by 0.3 % on average, 1 % where the card adds its glow |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | PASS | PROVED engine, PROVED custom; all 4 bugs refused |

## What changed, next to other engines

| Usual in Unity, Unreal, Godot | Here |
|---|---|
| A particle system with modules or a graph | `effect`: a program that places each particle at any moment of its life. No state, so an AI can look at any moment, and saves hold one number |
| Looping and burst emitters | `burst=0` and `burst=1` |
| Soft particles | `soft`: thinner toward the rim and where they meet a thing |
| Billboards, meshes | Balls and boxes, and balls of haze |
| Trails that stay behind, collisions | None. A cloud moves with its entity |

In the editor: effects in the list of assets with a picture of eight moments, dragged onto a thing or the ground, and `tex`, `model`, `anim` and `fx` offer the names there are.

## Performance

| `shot` of 480x270 | ms |
|---|---|
| `lantern.rw` without particles | 215 |
| with its fire and smoke | 280 to 330 |
| 4000 solid particles alone | 140 |
| 4000 soft ones, each 2 units wide | 840 |

## Found and fixed

- `soft = 0` made a particle solid, so smoke that faded out ended as a dark ball. Only a program that never sets `soft` makes solid ones now.
- The editor refused to put an asset on a thing that stands above it in the file, for textures too, since the feature exists. It now moves the asset up.

## Not checked

- A real graphics card. The haze needs blending with two outputs, which OpenGL 3.3 promises.
