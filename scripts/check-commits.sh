#!/usr/bin/env bash
# Every commit subject in a range is a conventional commit (AGENTS.md, Git).
# Usage: scripts/check-commits.sh <range>   e.g. origin/main..HEAD
set -euo pipefail
range=${1:?usage: check-commits.sh <range>}
pattern='^(feat|fix|docs|chore|refactor|test)(\([a-z0-9._-]+\))?!?: .+'
bad=0
while IFS=$'\t' read -r sha parents subject; do
  # A merge commit carries git's own subject.
  [[ $parents == *" "* ]] && continue
  if ! [[ $subject =~ $pattern ]]; then
    echo "not a conventional commit: ${sha:0:7} $subject" >&2
    bad=1
  fi
done < <(git log --format=$'%H\t%P\t%s' "$range")
exit $bad
