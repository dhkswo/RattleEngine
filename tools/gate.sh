#!/bin/bash
# The automatic part of docs/REVIEW.md. Exits with 1 if any of it fails.
cd "$(dirname "$0")/.." || exit 1
failed=0
check() { if [ "$2" = 0 ]; then echo "PASS $1"; else echo "FAIL $1"; failed=1; fi; }

touch host/build.rs
log=$(cargo build --release --manifest-path host/Cargo.toml 2>&1); status=$?
if grep -q '^warning' <<< "$log"; then status=1; fi
[ $status = 0 ] || echo "$log"
check "build" $status

log=$(cd host && cargo test --release 2>&1); status=$?
if [ $status = 0 ]; then grep -E '^test [a-z]' <<< "$log" | grep -v '^test result'; else echo "$log"; fi
check "tests, fuzz, determinism" $status

cargo run -q --release --manifest-path host/Cargo.toml --example bench; check "performance" $?

for game in games/*.rw; do
  out=$(echo check | host/target/release/rattle-engine "$game"); status=$?
  if [ $status != 0 ] || grep -q '^warn' <<< "$out"; then echo "$out"; status=1; fi
  check "$game" $status
done

if [ -x build/rattle-engine ]; then tools/compare.sh; check "Rattle build answers the same" $?
else echo "SKIP Rattle build: run tools/rattle-build.sh first"; fi
exit $failed
