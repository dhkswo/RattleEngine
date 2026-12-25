# Reflections

Branch `feature/reflections`, 2026-12-25 (KST), 4 cores, 15 GB, Linux in a container.

Round 1: **FAIL**. The new test `mirrors_show_what_is_around` asked for more red than a red ball gives in this light (80, not 90). The picture was right and the number was a guess. Fixed in the test only.

Round 2, verdict: **PASS**

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings. The Windows programs build too |
| 2 | Rattle | PASS | Stage 0 builds it; `compare.sh` finds all replies equal |
| 3 | Tests | PASS | 28 of the studio, 31 of the engine. All were run again after the fix |
| 4 | Fuzz | PASS | 60000 mutated commands |
| 5 | Performance | PASS | All within their limits, see below |
| 6 | Determinism | PASS | Only pictures change |
| 7 | Games | PASS | All load without `warn` |
| 8 | Tables | PASS | No new names |
| 9 | Documents | PASS | `AGENTS.md`, `docs/DESIGN.md`, the help of `rough` |
| 10 | Errors | PASS | No new ones |
| 11 | Picture | PASS | A wet floor, a mirror before textured, turned, holed and mesh things, and `lantern.rw`, by the CPU and by the card: they show the same things in the same places, 0.4 to 1 % apart on average |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | PASS | PROVED engine, PROVED custom; all 4 bugs refused |

## What changed, next to other engines

Unity, Unreal and Godot by default use pictures taken from fixed points, or what is on the screen already; tracing rays is an option for strong cards. Here a smooth thing sends a real ray in both renderers, so a mirror also shows what is behind the camera. The price is a limit: the nearest 32 smooth things show others, each the 48 that look largest from it. What is seen in a mirror is matt and has no mirrors of its own.

Highlights now follow GGX, as in those engines.

## Performance

`shot` of 480x270 in `lantern.rw`: 280 ms before, 335 ms now. The street there is smooth enough to mirror too. Scenes without smooth things cost what they did.

## Found and fixed

- The old highlight had a wide veil: a perfect mirror was nearly white around the sun. A mirror can now be a mirror.

## Not checked

- A real graphics card. The shader's loop over 48 things is made for one; the software card here takes it well.
- Particles don't show in mirrors when they are soft.
