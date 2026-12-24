# animation and sound, round 1

Branches `feature/animation` and `feature/sound`, commit 60c531b, 2026-12-24. Machine: 4 virtual cores of a 2.3 GHz Xeon, Linux.

Verdict: PASS

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Build | PASS | `tools/gate.sh`: no errors or warnings |
| 2 | Rattle | PASS | Stage 0 built it with no item of `engine` or `app` refused. Replies and pictures of three games, a tune and a mix are equal byte for byte |
| 3 | Tests | PASS | 17 of 17, overflow checks on |
| 4 | Fuzz | PASS | 60000 mutated commands |
| 5 | Performance | PASS | Table below |
| 6 | Determinism | PASS | Dump and save lead to the same hash, also in the middle of a fade |
| 7 | Games | PASS | All load without `warn`. `workshop.rw` has models, anims, sounds and a tune |
| 8 | Tables | PASS | Assets are in `dump` as source. What was played is dumped but not hashed, since it changes nothing |
| 9 | Documents | PASS | A test runs the examples of `help assets` |
| 10 | Errors | PASS | Tests `models_and_anims`, `sounds_and_tunes` |
| 11 | Picture | PASS | The sheets of the hero, walk and wave were looked at |
| 12 | Honesty | PASS | "Not checked" below |

## Performance

rustc build, one core. The bootstrap of the Rattle compiler ran beside it.

| Case | ms | Limit |
|---|---|---|
| Tick, 100 bodies | 0.073 | 1 |
| Tick, 1000 bodies | 2.135 | 16 |
| Tick, courtyard | 0.014 | 1 |
| Shot, courtyard | 19.3 | 250 |
| Look 80x24 | 0.576 | 10 |
| Save and load, 1000 bodies | 0.169 | 10 |
| Shot, workshop | 21.6 | 250 |
| Texture 128, 2 noises | 1.3 | 100 |
| Sound of 1 second | 24.2 | 100 |
| Tune of 32 steps, 4 instruments | 20.0 | 500 |

## Found and fixed

- A tune was split over lines, which a command can't be. It now has braces, as a model has.
- `fuzz` found nothing new.

## Not checked

- **Nobody has listened to a sound.** Level and pitch over time were read, and the test compares the pitch of notes with what was asked for.
- No proof has run.
- Models are rigid parts on joints. Skin that bends is not there.
