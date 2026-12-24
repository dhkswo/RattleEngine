# network, Custom, MCP and the Windows studio, round 1

Branches `feature/network`, `feature/custom`, `feature/mcp`, `feature/windows`, each on top of the one before, 2026-12-25. Machine: 4 virtual cores of a 2.3 GHz Xeon, Linux. Windows programs ran under Wine 9.

Verdict: FAIL

| # | Check | Result | Evidence |
|---|---|---|---|
| 2 | Rattle | FAIL | Stage 0 refused `read_dir`, and has no system calls for sockets, folders and time. No executable |
| 10 | Errors | FAIL | Through MCP, `shot C:/NAME` and `open` reached files outside the project |

The other checks passed.

## Fixed after round 1

- `app/src/system.rt` holds what stage 0 can't build, and `tools/stage0/system.rt` stands in for it there.
- MCP tools open, read and write only inside the project's folder, the Custom folder, and the game that a person has opened. Pictures and sounds have to end in `.png` and `.wav`. The test `mcp` tries six ways out.

# Round 2

Commit f1a17bf with this report's change to `tools/compare.sh`, 2026-12-25.

Verdict: PASS

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | No errors or warnings, for Linux and for `x86_64-pc-windows-gnu` |
| 2 | Rattle | PASS | Stage 0 made an executable. Its replies in 4 games, with a Custom folder and over MCP are equal byte for byte. It has no connections, so the network was not compared |
| 3 | Tests | PASS | 32 of 32, overflow checks on. One runs two processes that share a game over TCP |
| 4 | Fuzz | PASS | 60000 mutated commands, and mutated network messages |
| 5 | Performance | PASS | Table below. `look` takes 3.6 times as long as in the last report, since it now casts 4 rays for each letter so that small things aren't missed |
| 6 | Determinism | PASS | Dump and save lead to the same hash |
| 7 | Games | PASS | All load without `warn`. `tag.rw` is new, for two players |
| 8 | Tables | PASS | `player` and `follow` are in `dump`. Whose keys are held is in `hash` |
| 9 | Documents | PASS | `AGENTS.md`, `docs/DESIGN.md`, `docs/STUDIO.md` |
| 10 | Errors | PASS | Tests `a_shared_game`, `messages`, `funcs`, `custom_folder`, `mcp`, `json` |
| 11 | Picture | PASS | Every window was looked at in screenshots |
| 12 | Honesty | PASS | "Not checked" below |

## Performance

| Case | ms | Limit |
|---|---|---|
| Tick, 100 bodies | 0.063 | 1 |
| Tick, 1000 bodies | 2.109 | 16 |
| Tick, courtyard | 0.015 | 1 |
| Shot, courtyard | 19.3 | 250 |
| Look 80x24 | 2.075 | 10 |
| Save and load, 1000 bodies | 0.144 | 10 |
| Shot, workshop | 22.9 | 250 |
| Texture 128, 2 noises | 1.4 | 100 |
| Sound of 1 second | 24.5 | 100 |
| Tune of 32 steps, 4 instruments | 18.0 | 500 |

## The studio, tried by hand under Wine

- Keys move the player. In a game for two, arrows and WASD move one each.
- A value was changed, saved, refused when it was wrong, and undone. The file on disk was read after each.
- The chat sent a message, the personal instructions arrived, a tower appeared in the game on screen, and the second message went on with the same conversation. A stand-in (`host/examples/fake_claude.rs`) played Claude Code.
- An exported exe ran alone in an empty folder.
- What was played was recorded: 12 s of music with no gap longer than 5 ms after the start, while other work filled the machine.

## Not checked

- **Real Windows.** Neither exe has run there: SmartScreen, sound device, Korean input, high-resolution screens.
- **A chat with the real Claude Code.** It isn't signed in here. The flags were read from its documentation and accepted by version 2.1.358, which also connected to the MCP server on Linux.
- A shared game over a real network, or between Windows and Linux.
- No proof has run.
