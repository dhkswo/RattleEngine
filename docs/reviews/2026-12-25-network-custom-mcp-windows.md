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
