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
same() { if cmp "$2" "$3"; then echo "same $1"; else failed=1; fi; }
rattle=build/rattle-engine rustc=host/target/release/rattle-engine
rm -rf build/compare; mkdir -p build/compare

# Custom folders. The stage 0 build reads the names of a folder's files from `.names`.
cp -r examples/Custom build/compare/
for folder in build/compare/Custom build/compare/Custom/*/; do ls "$folder" > "$folder/.names"; done
commands='open games/tag.rw\ncustom\npress dash by 1\nstep 60\nstate\nopen nothing.rw\nsource AGENTS.md\n'
for build in rattle rustc; do
  printf "$commands" | "${!build}" --custom build/compare/Custom > "build/compare/custom.$build"
done
same "custom folder" build/compare/custom.{rattle,rustc}

# MCP
request() { echo "{\"jsonrpc\":\"2.0\",\"id\":$1,\"method\":\"$2\",\"params\":$3}"; }
for build in rattle rustc; do
  {
    request 1 initialize '{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}'
    request 2 tools/list '{}'
    request 3 tools/call '{"name":"run","arguments":{"commands":"open games/workshop.rw\nstep 30\nstate\nshot - 96 54"}}'
    request 4 tools/call '{"name":"read","arguments":{"path":"games/tag.rw"}}'
    request 5 tools/call '{"name":"read","arguments":{"path":"../secret"}}'
    echo '{"broken'
  } | "${!build}" --mcp > "build/compare/mcp.$build"
done
same "MCP" build/compare/mcp.{rattle,rustc}

# A game shared by the two builds. They compare their states every 30 ticks, and would say desync.
{ echo 'host 47113 2'; echo 'press right'; echo 'step 120'; echo state; } | $rattle games/tag.rw > build/compare/net.rattle &
sleep 3
{ echo 'join 127.0.0.1:47113'; echo 'press left'; echo 'step 120'; echo state; } | $rustc games/tag.rw > build/compare/net.rustc
wait
same "network game" <(tail -n +2 build/compare/net.rattle) <(tail -n +2 build/compare/net.rustc)
exit $failed
