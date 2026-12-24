#!/bin/bash
# Proves the engine's contracts, and yours. A proof covers the .rt sources as Rattle compiles them, not what rustc makes of them.
#
#   tools/prove.sh [--custom FOLDER] [--only engine|custom]     FOLDER/proofs is your crate (default: Custom)
#   tools/prove.sh --refuses                                    puts bugs in copies of fixed.rt, and wants each one refused
#
# The defaults are the contracts in engine/src, answered in engine/proofs. Without any contract, Rattle proves that a function
# has no undefined behavior. FOLDER/proofs adds your own: src/lib.rt with functions and contracts on top of the engine's, and,
# where the default tactic isn't enough, proofs/Lib.antt. examples/Custom/proofs shows one.
#
# Needs x86-64 Linux (on Windows: WSL2), Bazel 9.3.1, and Rattle's compiler in ../rattle/rattle/build/rattle, which its
# bootstrap.sh builds in some hours. RATTLE=PATH names another clone.
set -euo pipefail
cd "$(dirname "$0")/.."
custom=Custom only= refuses=
while [ $# -gt 0 ]; do
  case $1 in
    --custom) custom=$2; shift 2 ;;
    --only) only=$2; shift 2 ;;
    --refuses) refuses=1; shift ;;
    *) sed -n '2,13s/^# \?//p' "$0"; exit 2 ;;
  esac
done
rattle=$(realpath "${RATTLE:-../rattle}")/rattle
[ -x "$rattle/build/rattle" ] || { echo "error: no compiler at $rattle/build/rattle. Run bootstrap.sh there first"; exit 2; }

# Bazel looks for packages here after Rattle's own folder, so your crate can be anywhere. Rattle's own checks are shared.
work=$PWD/build/prove
rm -rf "$work"
mkdir -p "$work"
ln -s "$PWD/engine" "$work/engine"

# A prover that accepts everything would also say PROVED. fixed.rt stands alone, so it is quick to prove by itself.
if [ "$refuses" ]; then
  bugs=(
    's/^    if v < lo { lo } else/    if v < lo { hi } else/'
    's/^    clamp(v, -LIMIT, LIMIT)$/    clamp(v, -LIMIT, LIMIT + 1)/'
    's/^    a.saturating_mul(b) \/ ONE$/    a * b \/ ONE/'
    's/^    if b == 0 {$/    if b == 1 {/'
  )
  names=()
  for i in none "${!bugs[@]}"; do
    name=bug_$i
    names+=("//$name")
    mkdir -p "$work/$name/src" "$work/$name/proofs"
    cp engine/proofs/Lib.antt "$work/$name/proofs/"
    sed "s/name = \"engine\"/name = \"$name\"/" engine/BUILD.bazel > "$work/$name/BUILD.bazel"
    printf '#![dialect(Rust)]\npub mod fixed;\n' > "$work/$name/src/lib.rt"
    cp engine/src/fixed.rt "$work/$name/src/fixed.rt"
    if [ "$i" != none ]; then
      sed -i "${bugs[$i]}" "$work/$name/src/fixed.rt"
      if cmp -s engine/src/fixed.rt "$work/$name/src/fixed.rt"; then echo "error: bug $i no longer fits fixed.rt"; exit 2; fi
    fi
  done
  (cd "$rattle" && bazel build --keep_going "--package_path=%workspace%:$work" "${names[@]}") > build/prove-refuses.log 2>&1 || true
  failed=0
  for i in "${!bugs[@]}"; do
    # Refused has to mean an unproved goal in this copy, not some other error.
    if grep -A4 '^error: `fixed-.* has goals' build/prove-refuses.log | grep -q "bug_$i/src/fixed.rt"; then
      echo "REFUSED bug $i: ${bugs[$i]}"
    else
      echo "NOT REFUSED bug $i: ${bugs[$i]}, see build/prove-refuses.log"; failed=1
    fi
  done
  if grep -q "bug_none.* failed" build/prove-refuses.log; then echo "NOT PROVED the copy without a bug"; failed=1; fi
  exit $failed
fi

crates=()
if [ "$only" != custom ]; then crates+=(engine); fi
if [ "$only" != engine ] && [ -e "$custom/proofs/src/lib.rt" ]; then
  mkdir $work/custom
  for part in src specs proofs lemmas; do
    if [ -e "$custom/proofs/$part" ]; then ln -s "$(realpath "$custom/proofs/$part")" $work/custom/$part; fi
  done
  cat > $work/custom/BUILD.bazel << END
load("@rattle//bazel:rules.bzl", "rattle_library")

rattle_library(
    name = "custom",
    deps = ["//engine", "@rattle//library/alloc"],
)
END
  crates+=(custom)
fi
[ ${#crates[@]} -gt 0 ] || { echo "error: there is no $custom/proofs/src/lib.rt"; exit 2; }

failed=0
for crate in "${crates[@]}"; do
  if (cd "$rattle" && bazel build "--package_path=%workspace%:$work" "//$crate") > "build/prove-$crate.log" 2>&1; then
    echo "PROVED $crate"
  else
    grep -vE '^(Loading|Analyzing|INFO|\[|$)' "build/prove-$crate.log" | head -60
    echo "NOT PROVED $crate, see build/prove-$crate.log"
    failed=1
  fi
done
exit $failed
