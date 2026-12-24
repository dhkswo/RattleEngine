#!/bin/bash
# Runs the same commands through the Rattle build and the rustc build, and compares the replies byte for byte. Also one picture from each.
cd "$(dirname "$0")/.." || exit 1
failed=0
for game in games/*.rw; do
  commands='check\nhelp props\npress right\nstep 90\npress jump 3\nstep 40\nsave a\nstate\nlook 40 12\nmap xz 0 0 30 12 1\nspwan x\ndo @player.hpp = 1;\nstep 100\nload a\nstep 100\ndump\n'
  if cmp <(printf "$commands" | build/rattle-engine "$game") <(printf "$commands" | host/target/release/rattle-engine "$game"); then
    echo "same $game"
  else
    failed=1
  fi
  echo 'shot build/a.png 160 90' | build/rattle-engine "$game" > /dev/null
  echo 'shot build/b.png 160 90' | host/target/release/rattle-engine "$game" > /dev/null
  cmp build/a.png build/b.png || failed=1
  rm -f build/a.png build/b.png
done
exit $failed
