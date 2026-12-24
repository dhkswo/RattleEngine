# Merge gate

Each feature gets a branch `feature/NAME`. It merges to `main` only after a report in `docs/reviews/` with verdict PASS. On FAIL, write the report anyway, fix, and add a second round to the same report.

`tools/gate.sh` runs the automatic part and prints what the report needs.

| # | Check | Passes if |
|---|---|---|
| 1 | Build | rustc build has no errors or warnings |
| 2 | Rattle | `tools/rattle-build.sh` makes an executable, and `tools/compare.sh` finds both builds' replies equal |
| 3 | Tests | All pass, with overflow checks on |
| 4 | Fuzz | 60000 mutated commands: no panic, and no failed command changes the hash |
| 5 | Performance | `cargo run --release --example bench`: each case is within its limit, and none is more than 25% slower than the last report without a reason |
| 6 | Determinism | Dump and save restore the same future in each game |
| 7 | Games | Each `games/*.rw` loads with no `warn`, and at least one test plays one to its end |
| 8 | Tables | New state is in `hash` and `dump`; new names are in `schema.rt` |
| 9 | Documents | `AGENTS.md` and `docs/DESIGN.md` match the change. Commands shown there were run |
| 10 | Errors | Each new way to fail has a code, a hint and a test |
| 11 | Picture | If drawing changed, someone looked at a `shot` |
| 12 | Honesty | The report lists what was not checked, and claims no proof that hasn't run |
| 13 | Proofs | If `engine/src` or a proof changed: `tools/prove.sh --custom examples/Custom` says PROVED twice, and `tools/prove.sh --refuses` refuses every bug |

## Report form

```
# NAME, round N
Branch, commit, date, machine
Verdict: PASS or FAIL
| # | Result | Evidence |
Performance table
Found and fixed
Not checked
```
