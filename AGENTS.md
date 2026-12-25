# RattleEngine

A 3D game engine whose only user is an AI. No editor, no window: commands go in as text, and state, events, text views and PNGs come back. Written in [Rattle](https://github.com/anthropics/rattle).

Two jobs, two reading lists:

- **Make or play a game**: this page, then `help` in the engine. Don't read the source.
- **Change the engine**: `docs/DESIGN.md`, then `engine/src/schema.rt`, then the file that the table there names. Follow `docs/REVIEW.md` before a merge.

## Run

```sh
cargo build --release --manifest-path host/Cargo.toml      # any OS with Rust
host/target/release/rattle-engine games/courtyard.rw       # runs files, then reads commands from stdin; `open FILE` starts another
```

As an MCP server: `rattle-engine --mcp`, run in the folder that holds the games. For Claude Code: `claude mcp add rattle -- PATH/rattle-engine --mcp`. Its tools are `run` (the commands below; `shot - 480 270` returns the picture), `read` and `write`.

On Windows, people use `rattle-studio.exe` (`docs/STUDIO.md`): it is an editor for the game and has a chat with an AI, which reaches the running game through the same three tools. There, the game `main` is the one on screen, and several AIs can work at once: the tool `team` shows who is here and carries tasks and messages. Any MCP client joins the open studio with `rattle-studio --mcp`.

`tools/rattle-build.sh` builds the same sources with Rattle's own bootstrap toolchain (x86-64 Linux).

Keep one process open and write commands to its stdin. Or pass everything in one go: `printf 'step 60\nstate\n' | rattle-engine game.rw`. Exit status is 1 if any command failed.

## Protocol

- One command per line. An open `{` continues it over lines. `//` starts a comment.
- A reply is zero or more data lines, then exactly one line that starts with `ok` or `err`.
- `err CODE col=N got="..." hint="..."`. The hint is the nearest valid name or the accepted form. **A failed command changes nothing.** `help errors` lists the codes.
- Files given as arguments print only data lines and errors.

## The loop that works

1. Write the game as a `.rw` file: settings, `var`, `global`, `prefab`, `spawn`, then `rule`. Tags, vars, globals and prefabs come before the rules that use them.
2. Load it, then `check`. It warns of signals nobody handles, tags nothing has, and names that aren't alive.
3. `save start`. Drive it: `press right`, `step 60`, `state #player`. `load start` retries from the same state, with the same result.
4. Assert, don't eyeball: `step 600 until $score > 0`, then `expect @player.hp == 3`.
5. Look only when layout matters: `look` (text, cheap), `map xz X Z W H CELL` (text), `shot a.png 480 270` (image).

Cheapest views first: `eval` one value, `expect`, `state @e`, `diff`, `state`, `look`, `shot`.

## Model

- **Entity**: a fixed set of properties (`help props`), plus every `var`. Reference it as `@name`, `@12` (its id), `self`, `other` or a local. Ids are never reused. Reference 0 is nothing.
- **Prefab**: a template. `spawn NAME from PREFAB prop=...` overrides it.
- **Tag**: `#enemy`. Rules and queries select by tag.
- **Rule**: `rule NAME on EVENT [when EXPR] { ... }`. The same name replaces it, also in a running game.
- **Numbers**: 16-bit fixed point. No floats, no clock, no threads. The same commands give the same `hash`.
- **Units**: y is up, sizes are full extents, angles are degrees, `vel` is per second, a tick is 1/60 s (`world rate`).

## Rules by example

```
var hp=3 cool=0
global score=0
prefab ball #ball body=dynamic shape=sphere size=0.4,0.4,0.4 bounce=0.8 ttl=300

rule walk on tick #player { self.vel.x = (key(right) - key(left)) * 5; }     // self = each entity with the tag
rule jump on press jump #player when self.ground != 0 { self.vel.y = 9; }
rule fire on tick #player when key(fire) && tick() >= self.cool {
  self.cool = tick() + 15;
  let b = spawn(ball, self.pos.x, self.pos.y + 1, self.pos.z);
  b.vel = sin(self.yaw) * 12, 2, cos(self.yaw) * 12;
}
rule hurt on hit #ball #enemy {              // self has #ball, other has #enemy
  other.hp -= 1;
  destroy(self);
  if other.hp <= 0 { $score += 1; destroy(other); emit(cleared, 0); }
}
rule won on signal cleared when count(#enemy) == 0 { end("win"); }
rule lift on tick #lift { self.vel.y = cos(tick() * 3) * 2; }                // kinematic: move it by vel
rule follow on tick { world.cam.x = @player.pos.x; world.look.x = @player.pos.x; }
rule wave on start { after(120, wave, 0); }                                   // timer
rule every on tick when every(60) { for e in #enemy { if sees(e, @player) { chase(e, @player, 3); } } }
```

## Making assets

Nothing is loaded from files. An asset is a short program in the rule language that the engine runs once, so text is its only source. `help assets` lists what each kind reads and sets.

```
texture grass 64 { let n = noise(u * 8, v * 8, 8) * 0.6 + noise(u * 32, v * 32, 32) * 0.4; color = blend(0x2f5a22, 0x7fa845, n); }
texture leaf 32 { color = blend(0x1f5d1a, 0x69b03c, noise(u * 8, v * 8, 8)); a = cells(u * 6, v * 6, 6) < 0.45; }
spawn floor body=static size=30,1,30 tex=grass tile=3 color=0xffffff
model hero {                                // parts hang on each other; all draw in the entity's axes, +z = front
  body size=0.5,0.6,0.3 at=0,0.1,0;
  arm_l of body size=0.14,0.5,0.14 at=0.33,0.25,0 off=0,-0.2,0;      // at = shoulder, off = from there to the box
  arm_r of body size=0.14,0.5,0.14 at=-0.33,0.25,0 off=0,-0.2,0;
}
anim walk 0.7 { arm_l.pitch = sin(p * 360) * 30; arm_r.pitch = -arm_l.pitch; body.y = abs(sin(p * 360)) * 0.04; }
spawn guide shape=model model=hero anim=walk body=kinematic size=0.7,0.8,0.4   // size is the collider
rule stop on release right #player { self.anim = none; }                       // a change of anim fades
sound hop 0.25 { out = square(300 + t * 1600) * (1 - t * 4) * 0.4; }           // per sample; hz and len are the note's
sound pluck 0.5 { out = low(saw(hz), 2500) * exp2(-t * 7) * min((0.5 - t) * 20, 1); }
tune theme 120 { pluck 0.5 "c4 . e4 . g4 . e4 ."; hop 0.2 "x . . . x . . ."; } // a word is a quarter beat
rule band on start { music(theme, 0.5); }                                      // loops; play(hop, 1, self) plays once
```

How things look in the light (`games/lantern.rw`):

```
spawn coin shape=sphere color=0xffc24a metal=1 rough=0.2       // mirrors what is around it and the sky; rough=1 is dull
spawn pond body=static size=20,1,20 color=0x304050 rough=0.05     // wet; a mirror is color=0xffffff metal=1 rough=0
spawn lamp shape=sphere size=0.3,0.3,0.3 color=0xffc070 glow=1 light=7   // lights what is within 7 units, with shadows; also in a prefab
do @floor.bump = 1;                                            // the texture's bright parts stand out; 0 = flat
spawn sign size=3,1,0.1 color=0xff2080 glow=1                  // a large glowing thing lights what is near it a little, without light=
world indirect=1                                               // the default: light bounces, a red wall tints the floor, a closed room is dark until you put a lamp in it
world sky=0x1c2a52 horizon=0xb8674e fog=60 ambient=0.35        // dusk; half of a color is lost to the horizon's after 60 units
```

Particles are an `effect`: a program that places each of COUNT particles at any moment of its life, `p` = 0..1.

```
effect fire 0.8 40 { x = (r1 - 0.5) * 0.6 * (1 - p); z = (r2 - 0.5) * 0.6 * (1 - p); y = p * (1 + r3); size = 0.4 * (1 - p); color = blend(0xffd060, 0xc02010, p); glow = 1; soft = 0.7; }
effect pop 0.5 30 { let a = r1 * 360; x = cos(a) * p * 2; z = sin(a) * p * 2; y = r2 * p * 3 - p * p * 2; size = 0.15 * (1 - p); }   // without soft: solid balls
spawn torch shape=none fx=fire pos=0,1,0                       // goes on for ever; the entity's color is what `color` starts with
prefab burst shape=none fx=pop burst=1 ttl=30                  // all at once, one life; spawn(burst, x, y, z) where something breaks
```

1. Define it. The reply counts warnings, such as copies that meet at a seam.
2. `asset NAME` describes it in text. `asset NAME a.png` writes it for you to look at: a model from four sides, an anim in eight steps, an effect as a burst at seven moments and then as it goes on. You can't hear a sound, so read `asset NAME`: level and pitch over time. `asset NAME a.wav` and `mix a.wav` are for people.
3. Define it again to change it. Everything that uses the name changes with it, also in a running game.

`games/workshop.rw` has one of each. A program can't read entities, globals, keys or `rand`; use `noise`, `hash` and `cells`.

## Your own additions

`func ease(t) { return t * t * (3 - 2 * t); }` makes a function for rules and assets. Everything built in keeps its meaning: a func can't take a built-in name, and no command changes the engine.

A folder `Custom` beside you, or `--custom FOLDER`, holds what you want in every game. `open FILE.rw` starts anew with `Custom/*.rw`, the file, then `Custom/NAME_OF_THE_FILE/*.rw`, which can replace the game's rules by name. `examples/Custom` shows both. `source` prints the engine's code and documents.

Claims that hold for every input, proved by Rattle, go in `Custom/proofs` (`examples/Custom/proofs`, then `tools/prove.sh --custom FOLDER`). They are about Rattle code on top of the engine's functions, not about `.rw` rules. Proving needs x86-64 Linux or WSL2 and Rattle's compiler, which takes hours to build. Playing needs neither. What the engine has proved about itself is in `docs/DESIGN.md`.

## Several players

Give each hero `player=1`, `player=2`; `key()` and `on press` then hear only that player. `press right 30 by 2` tries it alone. `host 7777 2` on one machine and `join ADDRESS:7777` on the other share the game: both `press` and `step` as usual, and a tick runs once everyone's moves are in. `follow @red 0 5 8` is a camera of your own. `games/tag.rw` is an example, `help network` has the rest.

## Facts that bite

- `body` defaults to `none`: drawn, moved by `vel`, never collides. Give floors `body=static`.
- Colliders are axis-aligned boxes and spheres. `yaw` and `pitch` turn only the picture. A mesh collides as its box.
- `static` never moves by `vel`, but a rule may set its `pos`. Move platforms as `kinematic` with `vel`, so that riders come along.
- Friction acts on whatever sets `vel` too. For a hero that rules steer, set `friction=0`, or add the ground's `vel` as `games/platformer.rw` does.
- After `destroy(e)`, `count` and `for` skip it at once, but its properties stay readable until the tick ends.
- A sensor reports `hit` and `leave` and pushes nothing. `leave` does not fire for an entity that was destroyed.
- A rule that divides by 0 or touches a dead reference stops, and prints one `fault` event. Test with `exists(e)`.
- `=` on `pos`, `vel`, `size` and `off` takes three values: `self.vel = 0, 5, 0;`. For one axis write `self.vel.y = 5;`.
- After `end("...")`, `step` refuses until `load`, `reset` or `raw over 0`.
- `color` multiplies `tex`. Give `color=0xffffff` to see a texture as it was made.
- An anim that stands on the ground should keep `lowest_point` in `asset NAME` near `at_rest`, or the feet sink or float.
- Sounds don't change the game: `hash` ignores them. `mix` lists what was played.
- A shared game is not encrypted and has no password. Use it on a local network or a VPN.
- Particles touch nothing and don't change the `hash`. They move with their entity and leave no trail. A picture shows at most 4000.
- A model's parts are rigid: joints turn, skin doesn't bend.
