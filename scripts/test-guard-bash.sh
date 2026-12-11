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
# ITM40: a prefix word or an assignment before the command, and the command
# inside a substitution, are still commands.
run 2 'sudo git add -A'
run 2 'command git add .'
run 2 'exec git add -A'
run 2 'env git add -A'
run 2 'time git add -A'
run 2 'FOO=1 make check | tail'
run 2 'FOO=1 sudo git add -A'
run 2 'sudo FOO=1 git add -A'
run 2 'echo $(git add -A)'
run 2 'echo $(cd x && git add -A)'
run 2 'out=`git add .`'
run 2 'echo `git add -A`'
run 2 'echo $(sudo git add -A)'
run 2 'x=$(pgrep -f "make check")'
# ITM41: a boundary character inside quoted text does not start a command.
run 0 'git commit -m "x; git add -A here"'
run 0 $'git commit -m \'first line\ngit add -A here\nlast line\''
run 0 $'git commit -F - <<EOF\nfix: a message\ngit add -A here\nEOF'
run 0 $'git commit -F - <<\'EOF\'\ngit add -A here\nEOF'
run 0 "echo '\$(git add -A)'"
run 0 'git commit -m "make check | tail"'
# A substitution inside a double-quoted span or an unquoted heredoc still runs,
# so the words in it are a command.
run 2 'echo "$(git add -A)"'
run 2 'echo "`git add -A`"'
run 2 $'cat <<EOF\n$(git add -A)\nEOF'
# What follows a heredoc terminator is a command again.
run 2 $'git commit -F - <<EOF\nfix: a message\nEOF\ngit add -A'
# An unterminated quote is matched as written.
run 2 'git commit -m "x; git add -A'
run 2 $'git commit -m \'first line\ngit add -A'
# ITM44: git stash takes the run's records and the build's diff with it.
run 2 'git stash'
run 2 'git stash push'
run 2 'git stash pop'
run 2 'git stash apply'
run 2 'git stash -u'
run 2 'sudo git stash'
run 2 'cd x && git stash push'
run 2 'echo $(git stash)'
run 0 'git stash list'
run 0 'git stash show'
run 0 'git stash list --stat'
run 0 'git stash show -p'
run 0 'git status'
[ "$fail" -eq 0 ] && echo "guard-bash: ok"
exit "$fail"
