# Design

## Files, in the order to read them

| File | Owns | Change it to |
|---|---|---|
| `engine/src/schema.rt` | Every name the engine knows: properties, settings, functions, events, commands, errors | Add a property, setting or function |
| `world.rt` | All state, in one `World: Clone` | Add state. Then also cover it in `hash` and in `dump.rt` |
| `tick.rt` | Order of a tick, the trigger queue, which entities a rule runs for | Add an event |
| `lexer.rt`, `compile.rt` | Text to bytecode in one pass | Change the syntax |
| `vm.rt` | Runs bytecode; every function's body | Implement a function |
| `physics.rt` | Bodies, contacts, ray casts | |
| `nav.rt` | `sees` and `chase` | |
| `make.rt`, `noise.rt` | Asset programs, their products (`Bank`), what `asset` says of them | Add a kind of asset |
| `rig.rt` | Skeletons, poses, fades | |
| `effect.rt` | Particles: where each is at a time | |
| `sound.rt` | Oscillators, tunes, what is playing, the mix | |
| `render.rt`, `png.rt` | Ray caster, picture file | |
| `bounce.rt` | Light that comes from other things: a grid of probes | |
| `report.rt` | `state`, `diff`, `look`, `map`, event lines | |
| `dump.rt` | State as commands | |
| `engine.rt` | Commands, replies, saves | Add a command |
| `fixed.rt`, `text.rt` | Numbers and bytes | |
| `net.rt` | Text of the network messages, and moves into the world | |
| `app/src/` | The only IO: `main.rt` pipes, `files.rt` files and Custom, `session.rt` sockets, `mcp.rt` the MCP server (with `engine/src/json.rt`), `team.rt` what several AIs at one server share, `library.rt` these sources, `system.rt` what stage 0 of Rattle has no system calls for: folders, connections, time (`tools/stage0/system.rt` stands in there) | |
| `host/src/studio/` | The Windows windows. rustc only: `play.rs` the game's thread, `win.rs` and `panels.rs` Win32, `edit.rs` what the editor does, `assets.rs` pictures of assets and the list of files, `chat.rs` Claude Code and its way back in, `data.rs` values in a file, `pack.rs` a game inside the exe, `desk.rs` files dropped on it, clipboard, Explorer, screens, crashes, `pad.rs` gamepads | |

## Recipes

- **Property**: a row and an index constant in `schema.rt`, and `PROPS`. Parsing, checks, `help`, `state`, `diff`, `dump` and `hash` follow from the row. Then use it where it matters.
- **Function**: a row in `FUNC` and its `F_` constant, a match arm in `vm.rt`. Pure ones go up to `F_RAND`, those of sounds up to `F_LOW`, queries up to `F_TOUCHING`, and those with effects after, since `engine.rt` uses that order to know which commands need a backup.
- **Command**: a row in `COMMAND`, a branch in `define`, `play`, `inspect` or `keep`. If it can fail after its first write, name it in `acts`.
- **Event**: a row in `EVENT`, an `E_` constant up to `E_SIGNAL`, a `Trigger` where it happens.

## Decisions

| Decision | Why |
|---|---|
| Fixed point, never floats | The same result everywhere, and no NaN to rule out in Rattle's proofs |
| The core does no IO. It returns `Reply { text, file }` | Contracts can speak of pure functions; `main` stays thin |
| `enum Op` and `match`, no `dyn` | The set is closed, and `dyn` is the hardest thing to prove about |
| Entities are owned by one `Vec` and refer to each other by id | No shared mutable objects. A dead id is detected, never dangling |
| Rules return triggers through a queue, not callbacks | Observers without references between objects |
| `World: Clone` is the save system | Trying a future and going back is one command |
| Assets are programs in the rule language | One syntax to know, a few lines instead of a file, and they diff, dump and replay as text |
| The world keeps an asset's source, the bank its product | Saves and backups stay small. The bank only grows, so an old save still finds its products |
| A particle has no state: its program places it anew from its number and the time | Nothing to save, hash or send, and any moment can be looked at without the ones before. The price: a cloud moves with its entity and leaves no trail |
| A shared game sends key moves, not state | Every machine has the whole game, so an AI can look at all of it. It needs the same future everywhere, which fixed point gives; hashes check it |
| A `func` is copied to where it is called | No frames at run time, and it works in assets as in rules. Each sound that calls it keeps its own oscillators |
| Errors are values with a position and a hint | The reader repairs its command in one turn |
| A failed command changes nothing | No partial state to reason about |
| Tables drive the parser and the help | The documentation can't fall behind |

Patterns, for a reader who knows them by name: Prototype (`Prefab`), Command and Interpreter (`Op`, `vm.rt`), Observer (`Trigger`, rules), Memento (`save`, `dump`), Strategy (collision by shape), Facade (`Engine::run`).

## The studio

- One thread owns the pace of the game. Windows, the AIs' connections and that thread share one `mcp::Server` behind a lock, so the AIs and the person work on the same game. While an AI works on it, the game on screen waits.
- A ray doesn't try every item. `scene` in `render.rt` projects each item to tiles of the picture, and to a grid as seen from the sun for shadows, and a ray tries what its tile lists. A tile may list too many, never too few: the picture is the same as from `sorted(.., false)`, which the test `sorted_pictures_show_the_same` compares. After a change there, `cargo run --release --example pictures` in `host` must print the same hash as before, unless the change is meant to be seen.
- Light has one set of formulas: hemisphere light, a sun with a highlight, up to 16 lamps with shadows, mirrors, fog. What is smoother than `rough=0.6` sends one ray into the 48 things that look largest from it, and shows them matt; past the 32 nearest mirrors, only the sky. The card traces the same rays in its shader, from the same lists (`mirrors`). Colors are squared before the sums and rooted after. `surface` in `render.rt` has them in fixed point, `gpu.rs` in the studio in floats: change both. The card adds softer shadows, darker corners and a halo around what glows (only as far as it is brighter than 1.5 times the picture's average, and never over the thing itself, since games use `glow=1` for unlit scenery too), so an AI's `shot` and the person's screen are alike but not equal.
- Light from everywhere passes a grid of 12 x 6 x 12 probes around what the camera looks at (`bounce.rt`). Each sends 50 rays and keeps the light for six sides, and how far the next thing is on each axis, so that light doesn't come through walls. A `shot` makes them anew, so it depends on nothing before it. The studio keeps them from one picture to the next and renews an eighth each time (`next_scene`).
- Solid particles are items like any other. Soft ones are `Puff`s: `veils` lights and sorts them once, then both renderers lay them over the picture, thickest in the middle and thinner where they meet something.
- The studio may leave out light (`Grade` in `play.rs`): a slow computer first loses mirrors and most lamps' shadows, then rows. An AI's `shot` always has all of it.
- The card keeps a lamp's six shadow maps (`Kept` in `gpu.rs`) and draws a side again only if something in it changed: `casts` is a print of all that a shadow depends on. New state of a thing that shows in its outline has to go into `casts`. `rattle-studio --picture` counts the sides that were drawn, and compares the last picture with one whose shadows are all new (`off`, the largest difference of a color, 0 to 255).
- `gpu.rs` draws with OpenGL 3.3 into its own sheets and reads the pixels back, so the editor paints over a picture the same way with and without a card. Each failure ends in the CPU's way. A file in the settings folder stands from the first use of the card until it has drawn, so a driver that crashes does so once.
- Pictures have their own pace, up to the most that the settings allow. Ticks keep theirs (`world rate`), so results don't depend on it. Above the tick rate, a picture shows things on their way from the last tick to this one (`Before` in `play.rs`), a tick late.
- Commands in a game other than `main` run as a `Job` that has taken the game out of the server, so several AIs work side by side. The same game takes turns.
- Each connection is a member of `Team`. News for a member is added to the answer of whatever tool it calls next. An idle AI with mail is started again, at most `MOST_WAKES` times after the person has spoken, since each start costs the person's usage.
- A teammate's words are marked `[from teammate ...]` and the person's `[from the person]`. Names and texts are cleaned so that no AI can pass for the person.
- `write` refuses a file that someone else has changed since this member last read it.
- The `.rw` file stays the only source. An edit replaces the bytes of one value or one `spawn`, is kept only if the file then loads with no more errors, and opens the game again. So a person and an AI work on the same text, and undo is the text before. While the game runs, edits go through `do` and leave the file alone.
- An entity's id leads back to its command by loading the file command by command. If someone else has written the file, the ids are made anew, and a selection that would now be another thing is dropped.
- `edit.rs` has its own camera in `f64`. The renderer sees it as `world cam` and `look` for one picture, so neither the game nor its hash knows of it.
- The chat starts Claude Code with no tools but this engine's. Claude Code starts `rattle-studio --bridge PORT`, which carries lines over 127.0.0.1 to the open window. A random token, passed in the environment, keeps other programs out. `rattle-studio --mcp` finds port and token in the user's own settings folder.
- An exported game is a copy of the exe with the game's text at its end.
- Changing a value rewrites only its characters in the `.rw` file. It is saved only if the file then loads with no more errors than before.

## Rattle

All modules are in Rattle's Rust dialect (`#![dialect(Rust)]`), limited to the part that rustc also accepts. That gives one source and two builds:

- `tools/rattle-build.sh`: Rattle's bootstrap toolchain, which is AnTT, the reference front end and the verified small backend. It checks no contracts or borrows, an overflow there has no defined result, and it optimizes little. The first run takes about half an hour on 4 cores.
- `host/`: rustc, with overflow checks on. It runs the tests and gives fast binaries on any OS.

`BUILD.bazel` files are for the full Rattle compiler, which has the prover. `tools/prove.sh` runs it. What it proves about `engine/`:

- **Every function: no undefined behavior, for any input.** The engine has no `unsafe`, so this is close to what Rust's own rules give, but here it is a theorem. It does not say that a function never panics, ends, or computes the right thing.
- **`clamp`, `limit`, `min`, `max`, `mul`, `div`, `floor`, `exp2`, `sin`, `cos`, `dot` and `cross` in `fixed.rt` are `#[total]`**: for any input they return, with no overflow, no division by zero and no panic. `abs` is too, except for the least `i64`.
- **`clamp`, `limit`, `abs`, `min`, `max`, `mul` and `div` also have `ensures`**, such as the range of the result.

**Not proved**: the rest of the engine's logic (physics, rules, pictures), that `sin` is a sine, and all of `app/` and `host/`. The proof covers the sources as Rattle compiles them. The Windows program is made by rustc from the same text with the contract lines taken out, so there the proof is about the algorithm and not the executable.

To add a contract, put it above the body in `engine/src`, each clause on a line of its own that starts with its keyword, since `host/build.rs` drops such lines. The default tactic (`engine/proofs/Lib.antt`) answers most; it loses track of long chains of products, so give one step a function with a contract, as `rise` and `fall` do. If a claim passes, check that it says enough: `tools/prove.sh --refuses` puts bugs in and wants each refused. A user's own claims go in `Custom/proofs` (`examples/Custom/proofs`).

Keep out of the shared part: `HashMap`, closures that capture `&mut`, trait objects, floats, and crates.

## Limits

4096 entities, 62 tags, 32 locals in a rule, 200000 operations in one rule run, 10000 triggers in a tick. `chase` searches 48 x 48 cells of one unit around the pair. At most 16 substeps, so a body thinner than its speed / 960 per second can still tunnel.
