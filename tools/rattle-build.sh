#!/bin/bash
# Builds build/rattle-engine from the .rt sources with Rattle's bootstrap toolchain alone: AnTT runs the reference
# front end and the verified small backend. No contract is checked and little is optimized.
#
#   RATTLE=PATH tools/rattle-build.sh     PATH is a clone of anthropics/rattle (default: ../rattle)
#
# Needs x86-64 Linux, rustup, gcc and about 20 GB of memory with swap. The first run also translates the standard
# library, which is slow. Later runs keep that and redo only this project's two crates.
set -euo pipefail
shopt -s nullglob
cd "$(dirname "$0")/.."
root=$PWD rattle=$(realpath "${RATTLE:-../rattle}")/rattle work=$PWD/build/work
mkdir -p "$work"

if [ ! -x "$rattle/build/cargo/release/antt" ]; then
  (
    cd "$rattle"
    (cd ../antt && rustup target add x86_64-unknown-linux-musl)
    source bootstrap/steps.sh
    build_antt
  )
fi

# Stage 0 refuses a few parts of the standard library, so one file of the app has a simpler stand-in.
mkdir -p build/app
cp app/src/*.rt build/app/
cp tools/stage0/*.rt build/app/

{
  earlier=
  for crate in core os access heap global alloc std; do
    echo "$crate $rattle/library/$crate/src/lib.rt$earlier"
    earlier+=" $crate"
  done
  echo "engine $root/engine/src/lib.rt alloc global"
  echo "app $root/build/app/main.rt std engine"
} > build/crates

# Forget what came from older sources of this project.
now=$(cat engine/src/*.rt build/app/*.rt | sha256sum)
if [ "$now" != "$(cat "$work/ours" 2> /dev/null)" ] && [ -e "$work/Crate_engine" ]; then
  first=$(head -c 200 "$work/Crate_engine" | sed -En '1s/^[^=]*= \[\]; count = ([0-9]+).*/\1/p')
  (
    cd "$work"
    for file in Syntax*_engine* Syntax*_app* Part*_engine* Part*_app* Crate_engine Crate_app Imported_engine \
      Every Seen_engine Seen_app Ends BuiltIn Definers Main Whole made stubs Uncompiled; do
      rm -rf "$file" "src/$file.antt" "src/Step$file.antt"
    done
    rm -rf pieces/engine.* pieces/app.* src/{Syntax*_engine,Syntax*_app,Seen_engine,Seen_app,Every,Whole}.antt
    for file in Mir*; do
      n=${file#Mir}
      if [[ $n =~ ^[0-9]+$ ]] && ((n >= first)); then rm -f "$file" "src/$file.antt" "src/Step$file.antt"; fi
    done
  )
fi
echo "$now" > "$work/ours"

export PATH=$rattle/build/cargo/release:$PATH ANTT_CACHE_DIR=${ANTT_CACHE_DIR:-$root/build/antt-cache}
jobs=$(awk '/^MemAvailable/ { n = int($2 / 4.3e6); print (n < 1 ? 1 : n) }' /proc/meminfo)
JOBS=${JOBS:-$((jobs < $(nproc) ? jobs : $(nproc)))} WORK=$work \
  "$rattle/reference/stage0/stage0.sh" --unproved build/crates build/rattle-engine
echo "built build/rattle-engine"
