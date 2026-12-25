# The halo no longer covers the picture

Branch `feature/card-fixes`, 2026-12-25 (KST), 4 cores, 15 GB, Linux in a container.

Verdict: **PASS**

Seen in a person's running studio: hills, clouds and the sun of a side-scrolling game were white, and what stood before them was pale. The game draws its scenery with `glow=1`, which `help props` calls "unlit". The card's drawing took each such thing for a lamp and added up to 2.5 times its color as a halo, over the thing as well.

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings. The Windows programs build too |
| 2 | Rattle | n/a | `engine/src` and `app/src` are unchanged since the last report |
| 3 | Tests | PASS | As before. No test draws with a card; the pictures below are compared by hand |
| 4 | Fuzz | PASS | As before |
| 5 | Performance | PASS | All within their limits. With the software card a picture of `lantern` takes 236 to 242 ms, before 192 to 223 |
| 6 | Determinism | PASS | Only the card's picture changes |
| 7 | Games | PASS | All load without `warn` |
| 8 | Tables | PASS | No new names |
| 9 | Documents | PASS | `docs/DESIGN.md` |
| 10 | Errors | PASS | A color that is no number gives no halo |
| 11 | Picture | PASS | Difference from the CPU's picture: that game 9.7% before, 0.6% now; its night level 1.1%; `lantern` 1.2% before, 0.7% now; `courtyard` and `platformer` 0.2% |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | n/a | No proof and no engine source changed |

## What changed

- A halo comes only from what is brighter than 1.5 times the average of the picture, and in proportion to that. Daylight scenery has next to none, a lamp at night nearly all.
- A thing that glows keeps its own color. The halo lies around it.
- `rattle-studio --picture` loads the folder `Custom`, as the studio does.

Found by reading, never seen to go wrong, and made safe because drivers may differ: buffers are attached to their textures again after each upload, new shadow sheets start empty, and corners at the picture's edge no longer divide by 0.

## Not checked

- A real graphics card. The fault and the repair were seen with the software card.
- The average is that of the picture, so a halo may grow or shrink a little as the camera turns from light to dark.
