#!/bin/bash
# Runs the same commands through the Rattle build and the rustc build, and compares the replies byte for byte.
cd "$(dirname "$0")/.." || exit 1
failed=0
for game in games/*.rw; do
  commands='check\nhelp props\npress right\nstep 90\npress jump 3\nstep 40\nsave a\nstate\nlook 40 12\nmap xz 0 0 30 12 1\nspwan x\ndo @player.hpp = 1;\nstep 100\nload a\nstep 100\ndump\n'
  if cmp <(printf "$commands" | build/rattle-engine "$game") <(printf "$commands" | host/target/release/rattle-engine "$game"); then
    echo "same $game"
  else
    failed=1
  fi
done
exit $failed
