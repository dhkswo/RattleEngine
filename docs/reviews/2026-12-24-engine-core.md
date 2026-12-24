# engine-core, round 1

Branch `feature/engine-core`, the last commit before the merge, 2026-12-24. Machine: 4 virtual cores of a 2.3 GHz Xeon, Linux.

Verdict: PASS

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | `tools/gate.sh`: rustc build, no errors or warnings |
| 2 | Rattle | PASS | `tools/rattle-build.sh` made the executable, with no item of `engine` or `app` refused and no function left uncompiled. `tools/compare.sh`: both games' replies and pictures are equal byte for byte |
| 3 | Tests | PASS | 14 of 14, overflow checks on |
| 4 | Fuzz | PASS | 60000 mutated commands, no panic, hash unchanged after each failure. It failed first, see below |
| 5 | Performance | PASS | Table below. First report, so nothing to compare with |
| 6 | Determinism | PASS | Dump and save lead to the same hash as the original run |
| 7 | Games | PASS | Both load without `warn`. A test plays `platformer.rw` to its win |
| 8 | Tables | PASS | The dump test compares hashes, so state missing from `dump` shows if `hash` has it |
| 9 | Documents | PASS | A test runs the rules that `AGENTS.md` shows |
| 10 | Errors | PASS | The fuzz run reaches failures in bulk; the error test covers codes and hints. The two new `raw` errors are reached by the fuzz run only |
| 11 | Picture | PASS | A shot of each game was looked at |
| 12 | Honesty | PASS | "Not checked" below |

## Performance

rustc build, one core.

| Case | ms | Limit |
|---|---|---|
| Tick, 100 dynamic bodies with a rule each | 0.056 | 1 |
| Tick, 1000 dynamic bodies with a rule each | 1.919 | 16 |
| Tick, courtyard game with 2 path searches | 0.014 | 1 |
| Shot 320x180, courtyard, shadows on | 18.019 | 250 |
| Look 80x24, courtyard | 0.473 | 10 |
| Save and load, 1000 bodies | 0.120 | 10 |

The limits are for the rustc build. The Rattle build comes from stage 0, which barely optimizes, and is 60 to 100 times slower. It would miss the limit for both crowds. Measured from outside the process:

| Case | Rattle stage 0, ms | rustc, ms |
|---|---|---|
| Tick, 100 bodies | 4.57 | 0.045 |
| Tick, 1000 bodies | 120.5 | 1.85 |

Both builds end these runs with the same hash. The full Rattle compiler optimizes; its speed is not known here.

## Found and fixed

- A failed command could leave a change behind, such as `global a = 1 bad`. `Engine::run` now puts the world back.
- The fuzz run then found `do@player.vel = ...`, which the lexer reads as `do` and that guard did not. The guard now covers every word it does not know.
- `raw` accepted values outside a property's range, and a `next` id already in use.
- `fixed::div` was off by one unit for negative numbers.
- 0.6 printed as 0.60001. Numbers now print as the shortest decimal that reads back the same.
- `app/BUILD.bazel` would have asked for proofs that don't exist. It now says `proved = False`.

## Not checked

- **No proof has run.** No contract is stated or checked, and Rattle's stage 0 checks no borrows either. rustc's borrow checker accepts the same sources.
- The full Rattle compiler was not built, so the `BUILD.bazel` files have never been run.
- In the stage 0 build an overflow has no defined result. The rustc build, which panics there, ran the fuzz without one.
- One machine and one operating system only.
