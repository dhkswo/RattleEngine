# Pictures stay as large as the card can draw them

Branch `feature/steady-size`, 2026-12-25 (KST), 4 cores, 15 GB, Linux in a container.

Verdict: **PASS**

Read in the performance tab of a person's studio with a GeForce RTX 4070 Laptop: 16.1 ms a picture, 132 of 240 late, and only 113 rows.

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings. The Windows programs build too |
| 2 | Rattle | n/a | `engine/src` and `app/src` are unchanged since the last report |
| 3 | Tests | PASS | 36 of the studio; new: `keeps_pictures_large_enough` |
| 4 | Fuzz | PASS | As before |
| 5 | Performance | PASS | All within their limits. That person's game: 5.3 ms of each picture were bounced light, worked out before the card began; the rest of that preparation is 0.13 ms |
| 6 | Determinism | PASS | Only the person's picture changes, not the game or an AI's `shot` |
| 7 | Games | PASS | All load without `warn` |
| 8 | Tables | PASS | No new names |
| 9 | Documents | PASS | `docs/STUDIO.md` |
| 10 | Errors | PASS | If the thread with the light fails, the light of the picture before stays |
| 11 | Picture | PASS | `lantern` and the person's game ran in the studio with the software card |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | n/a | No proof and no engine source changed |

## What changed

- One late picture used to make the next ones smaller by an eighth, and they grew again only when a picture took less than half of its time. With 9 ms of work that doesn't depend on the size, that went down and never up. Now the middle one of seven counts, and pictures grow below three fifths of the time.
- If a smaller picture isn't faster by at least a third of what it is smaller, the size goes back, and stays for 30 seconds.
- The bounced light for the next picture is worked out by another thread while the card draws. It lags one picture more.
- The performance tab says how much of the drawing was waiting for the card.

## Not checked

- The RTX 4070 itself. What takes the rest of its 16 ms is not known; the new line in the performance tab will say whether it is the card.
