#!/usr/bin/env bash
# The Bash guard refuses what AGENTS.md forbids and lets the rest through.
set -u
guard="$(dirname "$0")/../.claude/hooks/guard-bash.sh"
fail=0
run() {
  local json
  json=$(python3 -c 'import json,sys; print(json.dumps({"tool_name":"Bash","tool_input":{"command":sys.argv[1]}}))' "$2")
  printf '%s' "$json" | bash "$guard" 2>/dev/null
  local rc=$?
  if [ "$rc" -ne "$1" ]; then echo "FAIL: '$2' exited $rc, want $1" >&2; fail=1; fi
}
run 2 'git add -A'
run 2 'git add .'
run 2 'cd x && git add --all'
run 2 $'git status\ngit add -A'
run 2 '(git add -A && true)'
run 2 'make check | tail -5'
run 2 'pgrep -f "make check"'
run 0 'git add crates/core/src/lib.rs'
run 0 'git add ./Makefile'
run 0 'make check'
run 0 'make check; echo $?'
# ITM34: the same words inside a quoted argument are not a command.
run 0 'git commit -m "chore: never git add -A here"'
run 0 'talita step add TSK114 --action "run make check | tail" | jq .'
[ "$fail" -eq 0 ] && echo "guard-bash: ok"
exit "$fail"
