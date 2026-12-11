#!/usr/bin/env bash
# PreToolUse guard for Bash: refuses the commands AGENTS.md's lessons forbid.
# Exit 2 blocks the call and shows stderr to the agent.
# A pattern matches only where the words are a command: at the start of the
# command string, after ; & | ( or a newline, or inside $( ) or backticks,
# behind any number of environment assignments and the prefix words sudo,
# command, exec, env and time. The same words inside an argument (a commit
# message, a --action text) are not a command and pass.
cmd=$(python3 -c 'import json,sys; print(json.load(sys.stdin).get("tool_input",{}).get("command",""))')
refuse() { echo "refused by .claude/hooks/guard-bash.sh: $1" >&2; exit 2; }
nl=$'\n'
bt='`'
b="(^[[:space:]]*|[[:space:]]*[;&|(${nl}${bt}][[:space:]]*)"
p="(([A-Za-z_][A-Za-z0-9_]*=[^[:space:]]*|sudo|command|exec|env|time)[[:space:]]+)*"
end="([[:space:]]|$|[)${bt}])"
if [[ $cmd =~ ${b}${p}git[[:space:]]+add[[:space:]]+(-A|--all|\.)${end} ]]; then
  refuse "stage by name; never 'git add -A' or 'git add .'"
fi
if [[ $cmd =~ ${b}${p}make[[:space:]]+(check|ci)([[:space:]][^|;&]*)?\| ]]; then
  refuse "run the gate in the foreground without a pipe, so its exit code is real"
fi
if [[ $cmd =~ ${b}${p}pgrep[[:space:]]+-f[[:space:]]+[\"\']?make ]]; then
  refuse "'pgrep -f make ...' matches itself; run the gate in the foreground"
fi
# The clone is shared: a stash takes the run's records and the build's diff out
# of the tree for as long as it stands. list and show only read.
if [[ $cmd =~ ${b}${p}git[[:space:]]+stash([[:space:]]+([^[:space:];|&()${bt}]+))? ]]; then
  case ${BASH_REMATCH[5]-} in
    list|show) ;;
    *) refuse "never 'git stash' here: it takes the run's records and the build's diff out of the shared clone. To show a test fails without a change, use the reviewer skill's worktree check (crates/talita/skills/reviewer.md): git worktree add <tmp> HEAD, copy in only the new or changed tests, run them there, then git worktree remove <tmp>" ;;
  esac
fi
exit 0
