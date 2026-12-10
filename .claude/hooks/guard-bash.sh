#!/usr/bin/env bash
# PreToolUse guard for Bash: refuses the commands AGENTS.md's lessons forbid.
# Exit 2 blocks the call and shows stderr to the agent.
# A pattern matches only where the words are a command: at the start of the
# command string, or after ; & | ( or a newline. The same words inside an
# argument (a commit message, a --action text) are not a command and pass.
cmd=$(python3 -c 'import json,sys; print(json.load(sys.stdin).get("tool_input",{}).get("command",""))')
refuse() { echo "refused by .claude/hooks/guard-bash.sh: $1" >&2; exit 2; }
nl=$'\n'
b="(^[[:space:]]*|[[:space:]]*[;&|(${nl}][[:space:]]*)"
if [[ $cmd =~ ${b}git[[:space:]]+add[[:space:]]+(-A|--all|\.)([[:space:]]|$) ]]; then
  refuse "stage by name; never 'git add -A' or 'git add .'"
fi
if [[ $cmd =~ ${b}make[[:space:]]+(check|ci)([[:space:]][^|;&]*)?\| ]]; then
  refuse "run the gate in the foreground without a pipe, so its exit code is real"
fi
if [[ $cmd =~ ${b}pgrep[[:space:]]+-f[[:space:]]+[\"\']?make ]]; then
  refuse "'pgrep -f make ...' matches itself; run the gate in the foreground"
fi
exit 0
