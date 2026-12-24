#!/bin/bash
# Proves the engine's contracts, and yours. A proof covers the .rt sources as Rattle compiles them, not what rustc makes of them.
#
#   tools/prove.sh [--custom FOLDER] [--only engine|custom]     FOLDER/proofs is your crate (default: Custom)
#
# The defaults are the contracts in engine/src, answered in engine/proofs. Without any contract, Rattle proves that a function
# has no undefined behavior. FOLDER/proofs adds your own: src/lib.rt with functions and contracts on top of the engine's, and,
# where the default tactic isn't enough, proofs/Lib.antt. examples/Custom/proofs shows one.
#
# Needs x86-64 Linux (on Windows: WSL2), Bazel 9.3.1, and Rattle's compiler in ../rattle/rattle/build/rattle, which its
# bootstrap.sh builds in some hours. RATTLE=PATH names another clone.
set -euo pipefail
cd "$(dirname "$0")/.."
custom=Custom only=
while [ $# -gt 0 ]; do
  case $1 in
    --custom) custom=$2; shift 2 ;;
    --only) only=$2; shift 2 ;;
    *) sed -n '2,12s/^# \?//p' "$0"; exit 2 ;;
  esac
done
rattle=$(realpath "${RATTLE:-../rattle}")/rattle
[ -x "$rattle/build/rattle" ] || { echo "error: no compiler at $rattle/build/rattle. Run bootstrap.sh there first"; exit 2; }

# A workspace of its own, so that your crate can be in any folder.
work=build/prove
mkdir -p $work
rm -rf $work/custom
ln -sfn "$PWD/engine" $work/engine
cat > $work/MODULE.bazel << END
bazel_dep(name = "rattle")
local_path_override(module_name = "rattle", path = "$rattle")
END
# Its options, and those of its user.bazelrc.
cat > $work/.bazelrc << END
import $rattle/.bazelrc
try-import $rattle/user.bazelrc
END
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
  if (cd $work && bazel build ${BAZEL_OPTIONS:-} "//$crate") > "build/prove-$crate.log" 2>&1; then
    echo "PROVED $crate"
  else
    grep -vE '^(Loading|Analyzing|INFO|\[|$)' "build/prove-$crate.log" | head -60
    echo "NOT PROVED $crate, see build/prove-$crate.log"
    failed=1
  fi
done
exit $failed
