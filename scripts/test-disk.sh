#!/usr/bin/env bash
# Agent-runnable tests for scripts/disk.sh.
#
# Every case builds a fake target dir, cargo home and temp folder under a
# temp folder of its own, and points disk.sh at them, so the real target dir,
# cargo home and /tmp are never read for a removal.
#
# Dependencies: bash, mktemp, du, df, find, awk, rm. Runs on Linux and macOS.
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
DISK="$HERE/disk.sh"
# macOS ends TMPDIR with a slash.
BASE=${TMPDIR:-/tmp}
TMP=$(mktemp -d "${BASE%/}/disk-test.XXXXXX") || exit 1
trap 'chmod -R u+w "${TMP:?}" 2>/dev/null; rm -rf "${TMP:?}"' EXIT

PASS=0
FAIL=0
CASE=0
RC=0
# A mtime far in the past, for leftovers that are stale.
OLD=202001010000

ok() { PASS=$((PASS + 1)); }
bad() {
  FAIL=$((FAIL + 1))
  printf 'FAIL: %s\n' "$*" >&2
}

# A fresh case: a target dir with debug and release profiles, a cargo home and
# a temp folder holding two leftover test folders and one unrelated folder.
new_case() {
  CASE=$((CASE + 1))
  CASE_DIR="$TMP/case$CASE"
  TARGET="$CASE_DIR/target"
  export CARGO_HOME="$CASE_DIR/cargo"
  export TMPDIR="$CASE_DIR/tmp"
  unset DISK_DF DISK_TMP_AGE_MIN
  mkdir -p "$TARGET/debug/incremental/session" "$TARGET/debug/deps" \
    "$TARGET/release/incremental/session" "$TARGET/release/build" "$TARGET/doc" \
    "$CARGO_HOME/registry/cache" "$CARGO_HOME/git/db" \
    "$TMPDIR/coding-crew-test.abc" "$TMPDIR/raul-pty-sweep-1" "$TMPDIR/other"
  printf 'cache' >"$TARGET/debug/deps/lib.rlib"
  printf 'info' >"$TARGET/.rustc_info.json"
  RC=0
  OUT="$CASE_DIR/stdout"
  ERR="$CASE_DIR/stderr"
}

run() {
  bash "$DISK" "$@" >"$OUT" 2>"$ERR"
  RC=$?
}

# A df -Pi stand-in that prints the canned text given as $1 and runs the real
# df for anything else.
fake_df() {
  printf '%s\n' "$1" >"$CASE_DIR/df-i.txt"
  printf '#!/bin/sh\ncase $1 in\n  -Pi) cat "%s" ;;\n  *) exec df "$@" ;;\nesac\n' \
    "$CASE_DIR/df-i.txt" >"$CASE_DIR/df"
  chmod +x "$CASE_DIR/df"
  export DISK_DF="$CASE_DIR/df"
}

expect_rc() {
  local want=$1 label=$2
  if [[ "$RC" == "$want" ]]; then
    ok
  else
    bad "$label: exit $RC, want $want; stderr: $(<"$ERR")"
  fi
}

# The value of a report row: its label is the first field, the value the rest.
value_of() {
  awk -v l="$1" '$1 == l { sub(/^ *[^ ]+ +/, ""); print; exit }' "$OUT"
}

expect_value() {
  local label=$1 want=$2 got
  got=$(value_of "$label")
  if [[ "$got" == "$want" ]]; then
    ok
  else
    bad "row $label: got '$got', want '$want'"
  fi
}

expect_present() {
  local label=$1 got
  got=$(value_of "$label")
  if [[ -n "$got" && "$got" != absent ]]; then
    ok
  else
    bad "row $label: got '$got', want a size"
  fi
}

expect_contains() {
  local file=$1 needle=$2 label=$3 text
  text=$(<"$file")
  if [[ "$text" == *"$needle"* ]]; then
    ok
  else
    bad "$label: '$needle' not found in $file"
  fi
}

expect_exists() {
  local path=$1 label=$2
  if [[ -e $path ]]; then
    ok
  else
    bad "$label: $path should exist"
  fi
}

expect_missing() {
  local path=$1 label=$2
  if [[ ! -e $path ]]; then
    ok
  else
    bad "$label: $path should not exist"
  fi
}

# Sets the mtime of the paths and of everything under them to the old date.
make_idle() {
  find "$@" -exec touch -h -t "$OLD" {} +
}

# 1. The report names the target's total, each profile and its incremental
# folder, the cargo caches and the temp folder's leftover test folders.
new_case
run report "$TARGET"
expect_rc 0 "report"
expect_present total
expect_present debug
expect_present debug/incremental
expect_present release/incremental
expect_value doc/incremental absent
expect_present registry
expect_present git
expect_value coding-crew-test.* 1
expect_value raul-pty-sweep-* 1
expect_contains "$OUT" 'used of' "temp folder space"
expect_exists "$TARGET/debug/incremental/session" "report removes nothing"

# 2. A missing target, cargo home and temp folder print absent and exit 0.
new_case
rm -rf "$TARGET" "$CARGO_HOME" "$TMPDIR"
run report "$TARGET"
expect_rc 0 "report of missing paths"
expect_value total absent
expect_value registry absent
expect_value git absent
expect_value space absent
expect_value inodes absent
expect_contains "$OUT" "target: $TARGET" "missing target is named"

# 3. A missing cargo home alone prints absent for its caches only.
new_case
rm -rf "$CARGO_HOME"
run report "$TARGET"
expect_rc 0 "report without a cargo home"
expect_value registry absent
expect_present debug

# 4. A report names no profile when the target dir has none.
new_case
rm -rf "$TARGET/debug" "$TARGET/release"
run report "$TARGET"
expect_rc 0 "report of an empty target"
if [[ -z "$(value_of debug)" ]]; then ok; else bad "an empty target names a profile"; fi

# 5. Missing arguments, an empty target and an unknown command are refused.
new_case
run report
expect_rc 2 "report without a target"
expect_contains "$ERR" "usage: disk.sh" "usage is printed"

new_case
run report ""
expect_rc 2 "report with an empty target"
expect_contains "$ERR" "the target dir is empty" "empty target is named"

new_case
run frobnicate "$TARGET"
expect_rc 2 "unknown command"
expect_exists "$TARGET/debug/incremental/session" "unknown command removes nothing"

# 6. clean removes each profile's incremental folder and nothing else.
new_case
run clean "$TARGET"
expect_rc 0 "clean"
expect_missing "$TARGET/debug/incremental" "debug incremental is removed"
expect_missing "$TARGET/release/incremental" "release incremental is removed"
expect_exists "$TARGET/debug/deps/lib.rlib" "debug deps stay"
expect_exists "$TARGET/release/build" "release build stays"
expect_exists "$TARGET/doc" "doc stays"
expect_exists "$TARGET/.rustc_info.json" "target file stays"
expect_exists "$TARGET" "target dir stays"
expect_exists "$CARGO_HOME/registry/cache" "registry stays"
expect_exists "$CARGO_HOME/git/db" "git cache stays"
expect_exists "$TMPDIR/coding-crew-test.abc" "temp folder stays"
expect_exists "$TMPDIR/raul-pty-sweep-1" "sweep folder stays"
expect_contains "$OUT" "removing $TARGET/debug/incremental" "clean names the debug removal"
expect_contains "$OUT" "removing $TARGET/release/incremental" "clean names the release removal"
expect_contains "$OUT" "freed" "clean names the size freed"

# 7. clean on a target with no incremental folder says so and removes nothing.
new_case
rm -rf "$TARGET/debug/incremental" "$TARGET/release/incremental"
run clean "$TARGET"
expect_rc 0 "clean with no incremental"
expect_contains "$OUT" "nothing to remove: no incremental caches under $TARGET" "clean says nothing was there"
expect_exists "$TARGET/debug/deps/lib.rlib" "clean with no incremental removes nothing"

# 8. clean on a missing target says so and touches nothing else.
new_case
rm -rf "$TARGET"
run clean "$TARGET"
expect_rc 0 "clean of a missing target"
expect_contains "$OUT" "nothing to remove: $TARGET is absent" "clean names the missing target"
expect_exists "$CARGO_HOME/registry/cache" "clean of a missing target leaves the registry"

# 9. A symlinked incremental folder is not followed or removed: its target
# lives outside the target dir and must stay.
new_case
mkdir -p "$CASE_DIR/outside/keep"
rm -rf "$TARGET/doc"
mkdir -p "$TARGET/doc"
ln -s "$CASE_DIR/outside" "$TARGET/doc/incremental"
run clean "$TARGET"
expect_rc 0 "clean with a symlinked incremental"
expect_exists "$CASE_DIR/outside/keep" "a symlinked incremental's target stays"
expect_missing "$TARGET/debug/incremental" "a real incremental is still removed"

# 10. The inode row reads its columns by header, so GNU and BSD df both give
# the inode counts, never the block counts.
new_case
fake_df "Filesystem Inodes IUsed IFree IUse% Mounted on
tmpfs 1000 400 600 40% /tmp"
run report "$TARGET"
expect_rc 0 "report with GNU df -Pi"
expect_value inodes "400 used of 1000 (40%)" "GNU inode row"

new_case
fake_df "Filesystem 512-blocks Used Available Capacity iused ifree %iused Mounted on
/dev/disk3s1 976490576 81234567 895256009 9% 400 600 40% /"
run report "$TARGET"
expect_rc 0 "report with BSD df -Pi"
expect_value inodes "400 used of 1000 (40%)" "BSD inode row"

new_case
fake_df "Filesystem Blocks Used"
run report "$TARGET"
expect_rc 0 "report with df -Pi without inode columns"
expect_value inodes unknown

# 11. clean refuses a folder that is not a cargo target dir, and removes nothing.
new_case
PLAIN="$CASE_DIR/plain"
mkdir -p "$PLAIN/x/incremental/session" "$PLAIN/a b/incremental"
run clean "$PLAIN"
expect_rc 2 "clean of a plain dir"
expect_contains "$ERR" "not a cargo target dir" "clean names the missing marker"
expect_exists "$PLAIN/x/incremental/session" "clean of a plain dir keeps its incremental"
expect_exists "$PLAIN/a b/incremental" "clean of a plain dir keeps a spaced incremental"

# 12. CACHEDIR.TAG alone is a cargo marker too.
new_case
rm -f "$TARGET/.rustc_info.json"
printf 'tag' >"$TARGET/CACHEDIR.TAG"
run clean "$TARGET"
expect_rc 0 "clean with CACHEDIR.TAG only"
expect_missing "$TARGET/debug/incremental" "clean with CACHEDIR.TAG removes the incremental"

# 13. clean refuses a target that resolves to / or to $HOME, even when $HOME
# holds a cargo marker and an incremental folder.
new_case
HOME_DIR="$CASE_DIR/home"
mkdir -p "$HOME_DIR/proj/incremental"
printf 'info' >"$HOME_DIR/.rustc_info.json"
ln -s "$HOME_DIR" "$CASE_DIR/home-link"
HOME="$HOME_DIR" bash "$DISK" clean "$HOME_DIR" >"$OUT" 2>"$ERR"
RC=$?
expect_rc 2 "clean of the home dir"
expect_exists "$HOME_DIR/proj/incremental" "clean of the home dir keeps its incremental"
HOME="$HOME_DIR" bash "$DISK" clean "$CASE_DIR/home-link" >"$OUT" 2>"$ERR"
RC=$?
expect_rc 2 "clean of a link to the home dir"
expect_exists "$HOME_DIR/proj/incremental" "clean of a link to the home dir keeps its incremental"
run clean /
expect_rc 2 "clean of /"
run clean //
expect_rc 2 "clean of //"

# 14. A removal that fails is reported: the cache left is named, the others
# still go, the status is 1 and nothing is reported as freed.
new_case
chmod a-w "$TARGET/debug"
run clean "$TARGET"
expect_rc 1 "clean with an unremovable incremental"
expect_exists "$TARGET/debug/incremental" "an unremovable incremental stays"
expect_missing "$TARGET/release/incremental" "the other incremental is still removed"
expect_contains "$ERR" "$TARGET/debug/incremental" "the cache left is named"
if [[ "$(<"$OUT")" == *freed* ]]; then
  bad "a failed clean reports freed"
else
  ok
fi
chmod u+w "$TARGET/debug"

# 15. A target that begins with a dash is a path, not an option.
new_case
mkdir -p "$CASE_DIR/-dash/debug/incremental/session"
printf 'info' >"$CASE_DIR/-dash/.rustc_info.json"
cd "$CASE_DIR" || exit 1
run clean -dash
cd "$TMP" || exit 1
expect_rc 0 "clean of a dash-led target"
expect_missing "$CASE_DIR/-dash/debug/incremental" "a dash-led target's incremental is removed"

# 16. clean removes the stale leftovers of both patterns and names the total.
new_case
rm -rf "$TARGET/debug/incremental" "$TARGET/release/incremental"
mkdir -p "$TMPDIR/coding-crew-test.old/sub" "$TMPDIR/raul-pty-sweep-old"
printf 'x' >"$TMPDIR/coding-crew-test.old/sub/file"
printf 'x' >"$TMPDIR/raul-pty-sweep-old/file"
make_idle "$TMPDIR/coding-crew-test.old" "$TMPDIR/raul-pty-sweep-old"
run clean "$TARGET"
expect_rc 0 "clean of stale leftovers"
expect_missing "$TMPDIR/coding-crew-test.old" "a stale coding-crew-test folder is removed"
expect_missing "$TMPDIR/raul-pty-sweep-old" "a stale raul-pty-sweep folder is removed"
expect_contains "$OUT" "freed" "clean names the leftovers freed"
expect_contains "$OUT" "from 2 leftover(s)" "clean counts the leftovers freed"
expect_exists "$TMPDIR/other" "clean keeps an unrelated folder"

# 17. A young leftover stays, and clean says how many it kept as recent.
new_case
rm -rf "$TARGET/debug/incremental" "$TARGET/release/incremental"
run clean "$TARGET"
expect_rc 0 "clean with only young leftovers"
expect_exists "$TMPDIR/coding-crew-test.abc" "a young coding-crew-test folder stays"
expect_exists "$TMPDIR/raul-pty-sweep-1" "a young raul-pty-sweep folder stays"
expect_contains "$OUT" "kept 2 recent leftover(s)" "clean names the recent leftovers kept"
expect_contains "$OUT" "nothing to remove: no stale leftovers in $TMPDIR" "clean says nothing stale was there"

# 18. An old folder with a recently changed file inside it stays.
new_case
rm -rf "$TARGET/debug/incremental" "$TARGET/release/incremental"
mkdir -p "$TMPDIR/coding-crew-test.mixed/sub"
printf 'x' >"$TMPDIR/coding-crew-test.mixed/sub/old"
make_idle "$TMPDIR/coding-crew-test.mixed"
printf 'x' >"$TMPDIR/coding-crew-test.mixed/sub/fresh"
run clean "$TARGET"
expect_rc 0 "clean with a folder changed inside"
expect_exists "$TMPDIR/coding-crew-test.mixed/sub/fresh" "a folder with a recent file inside stays"
expect_contains "$OUT" "kept 3 recent leftover(s)" "clean counts the folder kept as recent"

# 19. A symlink named like a leftover is kept, and its target is untouched.
new_case
rm -rf "$TARGET/debug/incremental" "$TARGET/release/incremental"
mkdir -p "$CASE_DIR/outside"
printf 'x' >"$CASE_DIR/outside/keep"
make_idle "$CASE_DIR/outside"
ln -s "$CASE_DIR/outside" "$TMPDIR/coding-crew-test.x"
run clean "$TARGET"
expect_rc 0 "clean with a symlink named like a leftover"
if [[ -L "$TMPDIR/coding-crew-test.x" ]]; then ok; else bad "the symlink was removed"; fi
expect_exists "$CASE_DIR/outside/keep" "a symlink's target stays"

# 20. A stale folder with another name, and a plain file named like a sweep
# folder, stay.
new_case
rm -rf "$TARGET/debug/incremental" "$TARGET/release/incremental"
make_idle "$TMPDIR/other"
printf 'x' >"$TMPDIR/raul-pty-sweep-x"
touch -h -t "$OLD" "$TMPDIR/raul-pty-sweep-x"
run clean "$TARGET"
expect_rc 0 "clean with other stale entries"
expect_exists "$TMPDIR/other" "a stale folder with another name stays"
expect_exists "$TMPDIR/raul-pty-sweep-x" "a plain file named like a sweep folder stays"

# 21. A stale leftover that cannot be removed is named, the status is 1 and
# nothing is reported as freed.
new_case
rm -rf "$TARGET/debug/incremental" "$TARGET/release/incremental"
mkdir -p "$TMPDIR/coding-crew-test.locked/sub"
printf 'x' >"$TMPDIR/coding-crew-test.locked/sub/file"
make_idle "$TMPDIR/coding-crew-test.locked"
chmod a-w "$TMPDIR/coding-crew-test.locked/sub"
run clean "$TARGET"
expect_rc 1 "clean with an unremovable leftover"
expect_exists "$TMPDIR/coding-crew-test.locked" "an unremovable leftover stays"
expect_contains "$ERR" "$TMPDIR/coding-crew-test.locked" "the leftover left is named"
if [[ "$(<"$OUT")" == *freed* ]]; then
  bad "a failed leftover clean reports freed"
else
  ok
fi
chmod u+w "$TMPDIR/coding-crew-test.locked/sub"

# 22. A refused target still has its temp leftovers cleaned: both outcomes are
# printed and the status is 2.
new_case
PLAIN="$CASE_DIR/plain"
mkdir -p "$PLAIN/x/incremental/session"
mkdir -p "$TMPDIR/coding-crew-test.old"
make_idle "$TMPDIR/coding-crew-test.old"
run clean "$PLAIN"
expect_rc 2 "clean of a refused target with a stale leftover"
expect_contains "$ERR" "not a cargo target dir" "the refusal is printed"
expect_contains "$OUT" "freed" "the leftover clean is printed"
expect_missing "$TMPDIR/coding-crew-test.old" "a refused target still removes a stale leftover"
expect_exists "$PLAIN/x/incremental/session" "a refused target keeps its incremental"

# 23. DISK_TMP_AGE_MIN sets the idle age; a value that is not a whole number
# is refused before anything is removed.
new_case
rm -rf "$TARGET/debug/incremental" "$TARGET/release/incremental"
mkdir -p "$TMPDIR/coding-crew-test.old"
make_idle "$TMPDIR/coding-crew-test.old"
export DISK_TMP_AGE_MIN=100000000
run clean "$TARGET"
unset DISK_TMP_AGE_MIN
expect_rc 0 "clean with a long idle age"
expect_exists "$TMPDIR/coding-crew-test.old" "a stale leftover stays under a longer age"
expect_contains "$OUT" "kept 3 recent leftover(s)" "the age override is counted"

new_case
export DISK_TMP_AGE_MIN=soon
run clean "$TARGET"
unset DISK_TMP_AGE_MIN
expect_rc 2 "clean with a bad idle age"
expect_contains "$ERR" "DISK_TMP_AGE_MIN" "the bad age is named"
expect_exists "$TARGET/debug/incremental/session" "a bad idle age removes nothing"

# 24. The report counts the leftovers in the folder clean removes them from:
# TMPDIR is a link to a fake folder that holds one.
new_case
rm -rf "$TMPDIR"
mkdir -p "$CASE_DIR/real-tmp/coding-crew-test.linked"
ln -s "$CASE_DIR/real-tmp" "$TMPDIR"
RESOLVED=$(cd -P -- "$CASE_DIR/real-tmp" && pwd -P)
run report "$TARGET"
expect_rc 0 "report of a linked temp folder"
expect_value coding-crew-test.* 1
expect_value resolved "$RESOLVED"

printf 'disk: %d passed, %d failed\n' "$PASS" "$FAIL"
((FAIL == 0))
