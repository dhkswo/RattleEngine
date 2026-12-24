# Frame pace and several AIs, round 1

Branches `feature/fps` and `feature/team`, 59f2bc9 (b3b814d adds documents only), 2026-12-25 (KST), 4 cores, 15 GB, Linux in a container.
The Rattle build of the same commit took 9 minutes.

Verdict: **PASS**

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No warnings. The Windows programs build too |
| 2 | Rattle | PASS | `compare.sh`: same replies for four games, the custom folder and MCP |
| 3 | Tests | PASS | 13 of the studio and 24 of the engine, overflow checks on |
| 4 | Fuzz | PASS | 60000 mutated commands |
| 5 | Performance | PASS | Table below. `engine/` didn't change; other programs were running, so the times are higher than last time |
| 6 | Determinism | PASS | Dump and save lead to the same hash. Pictures between ticks don't touch the game |
| 7 | Games | PASS | All load without `warn` |
| 8 | Tables | PASS | The team is not part of a game's state |
| 9 | Documents | PASS | `AGENTS.md`, `docs/DESIGN.md`, `docs/STUDIO.md` |
| 10 | Errors | PASS | `write` names who changed the file and what to do |
| 11 | Picture | PASS | Under Wine: 87 a second at a limit of 144, while a build used 3 of 4 cores |
| 12 | Honesty | PASS | "Not checked" below |
| 13 | Proofs | not needed | `engine/src` didn't change |

## What was tried

- Two AIs in the studio under Wine: one gave a task, the other woke up by itself, wrote the file and ended it, and the first was told.
- A third joined from outside through `rattle-studio.exe --mcp` and wrote to the others.
- A wrong or missing token gets no answer. A guest can't write outside the game's folder or leave it by `..`.
- A slow command on one game doesn't hold up the others.

## Not checked

- Real Windows, and a real, signed-in Claude Code. The AIs were a stand-in program that speaks the same protocol.
- How well real AIs share work, and what it costs.

## Found and fixed

- Answering kept the server locked in one case and stood still for ever. The lock is now let go by name.
- The windows' thread seldom got hold of the server. It now waits for a gap between two pictures.

## Performance

| Case | ms | Before | Limit |
|---|---|---|---|
| tick, 100 bodies with a rule | 0.093 | 0.061 | 1 |
| tick, 1000 bodies with a rule | 2.564 | 2.125 | 16 |
| tick, courtyard | 0.020 | 0.020 | 1 |
| shot 320x180, courtyard | 25.165 | 18.3 | 250 |
| look 80x24, courtyard | 2.808 | 2.302 | 10 |
| save + load, 1000 bodies | 0.199 | 0.143 | 10 |
| shot 320x180, workshop | 29.910 | 25.9 | 250 |
| texture 128, 2 noises | 2.021 | 1.2 | 100 |
| sound of 1 second | 31.424 | 19.3 | 100 |
| tune of 32 steps | 26.594 | 16.6 | 500 |
