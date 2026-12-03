#!/usr/bin/env bash
# Agent-runnable tests for scripts/pty-sweep.py.
#
# The tests put a fake `raul` behind --raul. It records the width, the height
# and the work folder of every call, prints a fixed number of rows, and can be
# told to overflow, fail, or print too few rows. No real terminal is touched.
#
# Every case runs under a wall-clock bound, so a missing script timeout fails
# the test instead of hanging it.
#
# Dependencies: bash, python3, mktemp, tr, findutils, sed, awk. It runs on
# Linux and macOS: the bound is Python's, since macOS has no timeout(1).
set -uo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SWEEP="$HERE/pty-sweep.py"
# macOS ends TMPDIR with a slash; the sweep reports paths without the double one.
BASE=${TMPDIR:-/tmp}
TMP=$(mktemp -d "${BASE%/}/pty-sweep-test.XXXXXX")
CASE_TIMEOUT=${CASE_TIMEOUT:-60}
if ! [[ "$CASE_TIMEOUT" =~ ^[1-9][0-9]*$ ]]; then
  CASE_TIMEOUT=60
fi
trap 'rm -rf "$TMP"' EXIT

# Runs a command under the wall-clock bound and exits 124 when it passes, as
# timeout(1) does.
bounded() {
  python3 -c '
import subprocess, sys
try:
    sys.exit(subprocess.run(sys.argv[2:], timeout=int(sys.argv[1])).returncode)
except subprocess.TimeoutExpired:
    sys.exit(124)
' "$CASE_TIMEOUT" "$@"
}

# BSD sed takes no bare -i, so an edit writes a copy and moves it back.
edit_file() {
  sed "$1" "$2" >"$2.edit" && mv "$2.edit" "$2"
}

# The number of lines in a file. BSD wc pads its count, so awk counts them.
line_count() {
  awk 'END { print NR }' "$1"
}

BIN="$TMP/bin"
mkdir -p "$BIN"
cat >"$BIN/raul" <<'FAKE'
#!/usr/bin/env bash
set -u
state=${FAKE_STATE_DIR:?FAKE_STATE_DIR not set}
width=""
height=""
work=""
icons=""
tab=none
while (($#)); do
  case "$1" in
    --render | --plain)
      shift
      ;;
    --width)
      width=${2:-}
      shift 2
      ;;
    --height)
      height=${2:-}
      shift 2
      ;;
    --icons)
      icons=${2:-}
      shift 2
      ;;
    --tab)
      tab=${2:-}
      shift 2
      ;;
    --*)
      printf 'fake raul: unknown option %s\n' "$1" >&2
      exit 2
      ;;
    *)
      work=$1
      shift
      ;;
  esac
done
printf '%s|%s|%s\n' "$width" "$height" "$work" >>"$state/calls"
printf '%s|%s\n' "$icons" "${CODING_CREW_ICONS-unset}" >>"$state/icon-calls"
printf '%s\n' "$tab" >>"$state/tab-calls"

if [[ -n ${FAKE_HANG_WIDTH:-} && $width == "$FAKE_HANG_WIDTH" ]]; then
  exec sleep 60
fi

if [[ -n ${FAKE_FAIL_WIDTH:-} && $width == "$FAKE_FAIL_WIDTH" ]]; then
  printf 'fake raul: simulated failure at %s\n' "$width" >&2
  exit 3
fi

rows=$height
if [[ -n ${FAKE_SHORT_WIDTH:-} && $width == "$FAKE_SHORT_WIDTH" ]]; then
  rows=$((height - 1))
fi

for ((row = 1; row <= rows; row++)); do
  columns=$width
  if [[ $row == 1 && -n ${FAKE_OVERFLOW_WIDTH:-} && $width == "$FAKE_OVERFLOW_WIDTH" ]]; then
    columns=$((width + 1))
  fi
  if [[ $row == 1 && -n ${FAKE_WIDE_WIDTH:-} && $width == "$FAKE_WIDE_WIDTH" ]]; then
    # Twenty wide characters are forty columns; the extra x overflows 40.
    for ((cell = 0; cell < 20; cell++)); do printf '界'; done
    printf 'x\n'
    continue
  fi
  if [[ $row == 1 && -n ${FAKE_COMBINING_WIDTH:-} && $width == "$FAKE_COMBINING_WIDTH" ]]; then
    # Each e plus its combining mark is one column.
    # The bytes, not \u escapes: bash 3.2, the macOS default, has none.
    for ((cell = 0; cell < width; cell++)); do printf 'e\xcc\x81'; done
    printf '\n'
    continue
  fi
  if [[ $row == 1 && -n ${FAKE_CLUSTER_WIDTH:-} && $width == "$FAKE_CLUSTER_WIDTH" ]]; then
    # Each woman-joiner-laptop sequence is one cluster of two columns; a
    # per-codepoint measure would count four and overflow.
    # Woman (U+1F469), zero-width joiner (U+200D), laptop (U+1F4BB), as bytes.
    for ((cell = 0; cell < width / 2; cell++)); do printf '\xf0\x9f\x91\xa9\xe2\x80\x8d\xf0\x9f\x92\xbb'; done
    printf '\n'
    continue
  fi
  printf '%*s\n' "$columns" '' | tr ' ' 'x'
done
FAKE
chmod +x "$BIN/raul"

PASS=0
FAIL=0
CASE=0
RC=0

ok() { PASS=$((PASS + 1)); }
bad() {
  FAIL=$((FAIL + 1))
  printf 'FAIL: %s\n' "$*" >&2
}

new_case() {
  CASE=$((CASE + 1))
  FAKE_STATE_DIR="$TMP/case$CASE"
  mkdir -p "$FAKE_STATE_DIR/tmp"
  export FAKE_STATE_DIR
  unset FAKE_FAIL_WIDTH FAKE_SHORT_WIDTH FAKE_OVERFLOW_WIDTH FAKE_HANG_WIDTH
  unset FAKE_WIDE_WIDTH FAKE_COMBINING_WIDTH FAKE_CLUSTER_WIDTH
  unset CODING_CREW_ICONS
  # The default output folder is a fresh one under TMPDIR; keep it inside the
  # case so the suite's own trap removes it.
  export TMPDIR="$FAKE_STATE_DIR/tmp"
  STDOUT="$FAKE_STATE_DIR/stdout"
  STDERR="$FAKE_STATE_DIR/stderr"
  RC=0
}

run_sweep() {
  bounded python3 "$SWEEP" "$@" >"$STDOUT" 2>"$STDERR"
  RC=$?
  if ((RC == 124)); then
    bad "case $CASE exceeded ${CASE_TIMEOUT}s wall-clock bound (script timeout missing or broken)"
  fi
}

expect_rc() {
  local want=$1 label=$2
  if [[ "$RC" == "$want" ]]; then
    ok
  else
    bad "$label: exit $RC, want $want; stderr: $(<"$STDERR")"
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

expect_not_contains() {
  local file=$1 needle=$2 label=$3 text
  text=$(<"$file")
  if [[ "$text" != *"$needle"* ]]; then
    ok
  else
    bad "$label: '$needle' unexpectedly found in $file"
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

expect_line() {
  local file=$1 number=$2 want=$3 label=$4 got
  got=$(sed -n "${number}p" "$file")
  if [[ "$got" == "$want" ]]; then
    ok
  else
    bad "$label: line $number is '$got', want '$want'"
  fi
}

expect_count() {
  local want=$1 got=$2 label=$3
  if [[ "$got" == "$want" ]]; then
    ok
  else
    bad "$label: got $got, want $want"
  fi
}

# 1. The success path: every width 40-120, the default height passed through,
# and a fresh temp folder reported, then removed because the sweep made it.
new_case
run_sweep --raul "$BIN/raul" --work mock-data/coding-crew/work
expect_rc 0 "success"
expect_contains "$STDOUT" 'sweep: 81 widths 40-120, height 40: every line fits; output removed' "success summary"
OUT=$(sed -n 's/^sweep output: //p' "$STDOUT")
if [[ "$OUT" == "$FAKE_STATE_DIR/tmp/raul-pty-sweep-"* ]]; then
  ok
else
  bad "default output folder is not a fresh temp folder: $OUT"
fi
expect_missing "$OUT" "default output folder is removed after a pass"
expect_count 81 "$(line_count "$FAKE_STATE_DIR/calls")" "one call per width"
expect_line "$FAKE_STATE_DIR/calls" 1 '40|40|mock-data/coding-crew/work' "first call"
expect_line "$FAKE_STATE_DIR/calls" 81 '120|40|mock-data/coding-crew/work' "last call"
expect_count 81 "$(grep -c '^nerd|unset$' "$FAKE_STATE_DIR/icon-calls")" "default renders name the nerd set"

# 1c. A pass with --out keeps every file: the folder is the caller's, so it is
# never removed.
new_case
run_sweep --raul "$BIN/raul" --out "$FAKE_STATE_DIR/kept" --work mock-data/coding-crew/work
expect_rc 0 "success with --out"
expect_contains "$STDOUT" "every line fits; output in $FAKE_STATE_DIR/kept" "pass with --out names the kept folder"
OUT="$FAKE_STATE_DIR/kept"
expect_count 81 "$(find "$OUT" -maxdepth 1 -type f -name '*.txt' | awk 'END { print NR }')" "one file per width"
for width in 40 41 60 100 120; do
  expect_exists "$OUT/$width.txt" "width $width file"
done
expect_missing "$OUT/39.txt" "below-range file"
expect_missing "$OUT/121.txt" "above-range file"
expect_count 40 "$(line_count "$OUT/40.txt")" "default rows in width 40"
expect_count 0 "$(awk 'length($0) != 40 { count++ } END { print count + 0 }' "$OUT/40.txt")" "width 40 rows are 40 columns"

# 1a. The icon set is passed to every render, and the sweep runs the render
# without the environment's choice: a developer's export cannot change it.
new_case
export CODING_CREW_ICONS=unicode
run_sweep --raul "$BIN/raul" --icons unicode --work work
expect_rc 0 "unicode set"
expect_count 81 "$(grep -c '^unicode|unset$' "$FAKE_STATE_DIR/icon-calls")" "every render names the unicode set and clears the environment"
expect_count 0 "$(grep -vc '^unicode|unset$' "$FAKE_STATE_DIR/icon-calls")" "no render keeps the environment's set"

new_case
export CODING_CREW_ICONS=unicode
run_sweep --raul "$BIN/raul" --work work
expect_rc 0 "default set under an exported environment"
expect_count 81 "$(grep -c '^nerd|unset$' "$FAKE_STATE_DIR/icon-calls")" "the default names nerd and clears the environment"

new_case
run_sweep --raul "$BIN/raul" --icons emoji --work work
expect_rc 2 "unknown icon set"
expect_contains "$STDERR" "invalid choice: 'emoji'" "unknown icon set is named"
expect_missing "$FAKE_STATE_DIR/calls" "unknown icon set runs no render"

# 1b. --tab reaches every render when it is given, and no render names a tab
# when it is not.
new_case
run_sweep --raul "$BIN/raul" --tab tasks --work work
expect_rc 0 "tab forwarded"
expect_count 81 "$(grep -c '^tasks$' "$FAKE_STATE_DIR/tab-calls")" "every render names the tab"

new_case
run_sweep --raul "$BIN/raul" --work work
expect_rc 0 "no tab given"
expect_count 81 "$(grep -c '^none$' "$FAKE_STATE_DIR/tab-calls")" "no render names a tab when none is given"

# 2. An explicit --out is used, created with its parents, and a --height is
# passed through.
new_case
run_sweep --raul="$BIN/raul" --height=12 --out="$FAKE_STATE_DIR/nested/out" --work=work
expect_rc 0 "explicit output and height"
expect_contains "$STDOUT" "sweep output: $FAKE_STATE_DIR/nested/out" "explicit output is reported"
expect_count 81 "$(find "$FAKE_STATE_DIR/nested/out" -maxdepth 1 -type f -name '*.txt' | awk 'END { print NR }')" "explicit output files"
expect_count 12 "$(line_count "$FAKE_STATE_DIR/nested/out/40.txt")" "height reaches the render"
expect_line "$FAKE_STATE_DIR/calls" 1 '40|12|work' "flags reach the render"
expect_count 0 "$(awk -F'|' '$2 != 12 || $3 != "work" { count++ } END { print count + 0 }' "$FAKE_STATE_DIR/calls")" "every call takes the height and work folder"

# 3. A line one column too wide fails the command and names the width, the
# line and the measured length. The failing file is still written.
new_case
export FAKE_OVERFLOW_WIDTH=57
run_sweep --raul "$BIN/raul" --work work
expect_rc 1 "overflow"
expect_contains "$STDERR" 'width 57' "overflow names the width"
expect_contains "$STDERR" 'line 1' "overflow names the line"
expect_contains "$STDERR" '58 columns' "overflow names the measured length"
expect_contains "$STDERR" '(limit 57)' "overflow names the limit"
expect_contains "$STDERR" '1 width failed' "overflow summary counts the failing width"
OUT=$(sed -n 's/^sweep output: //p' "$STDOUT")
expect_contains "$STDERR" "output kept in $OUT" "a failing sweep names the kept folder"
expect_exists "$OUT" "default output folder is kept after a failure"
expect_exists "$OUT/57.txt" "overflowing width file is written"
expect_count 58 "$(awk 'NR == 1 { print length($0) }' "$OUT/57.txt")" "overflowing row is one column too wide"
expect_exists "$OUT/40.txt" "widths before the overflow are written"
expect_exists "$OUT/120.txt" "widths after the overflow are written"
expect_not_contains "$STDERR" 'width 40' "no overflow is reported at 40"

# 4. A render that exits nonzero fails the command and names the width and
# the exit.
new_case
export FAKE_FAIL_WIDTH=77
run_sweep --raul "$BIN/raul" --work work
expect_rc 1 "raul failure"
expect_contains "$STDERR" 'width 77' "raul failure names the width"
expect_contains "$STDERR" 'exited 3' "raul failure names the exit"
expect_contains "$STDERR" 'simulated failure' "raul failure surfaces stderr"
OUT=$(sed -n 's/^sweep output: //p' "$STDOUT")
expect_exists "$OUT/77.txt" "failing width file is written"

# 5. An output that is shorter than the requested height fails: an overflow
# cannot hide in rows that were never drawn.
new_case
export FAKE_SHORT_WIDTH=63
run_sweep --raul "$BIN/raul" --height 12 --work work
expect_rc 1 "short render"
expect_contains "$STDERR" 'width 63' "short render names the width"
expect_contains "$STDERR" 'printed 11 rows' "short render counts the rows"
expect_contains "$STDERR" 'expected 12' "short render names the height"

# 6. The measurement is terminal columns, not characters: twenty wide
# characters overflow 40 where a character count would fit, and a combining
# mark costs no column.
new_case
export FAKE_WIDE_WIDTH=40
run_sweep --raul "$BIN/raul" --work work
expect_rc 1 "wide characters"
expect_contains "$STDERR" 'width 40: line 1 is 41 columns' "wide characters take two columns"

new_case
export FAKE_COMBINING_WIDTH=40
run_sweep --raul "$BIN/raul" --work work
expect_rc 0 "combining characters"
expect_contains "$STDOUT" 'every line fits' "a combining mark takes no column"

new_case
export FAKE_CLUSTER_WIDTH=40
run_sweep --raul "$BIN/raul" --work work
expect_rc 0 "joined clusters"
expect_contains "$STDOUT" 'every line fits' "a joined emoji cluster counts once"

# 7. A render that hangs is bounded: the gate fails instead of stalling.
new_case
export FAKE_HANG_WIDTH=40
run_sweep --raul "$BIN/raul" --timeout 1 --work work
expect_rc 1 "hung render"
expect_contains "$STDERR" 'width 40' "hung render names the width"
expect_contains "$STDERR" 'did not finish within 1s' "hung render names the bound"
OUT=$(sed -n 's/^sweep output: //p' "$STDOUT")
expect_exists "$OUT/40.txt" "hung width file is written"
expect_exists "$OUT/120.txt" "widths after the hung one are written"

# 8. The work folder is optional: omitted, raul receives no positional.
new_case
run_sweep --raul "$BIN/raul"
expect_rc 0 "no work folder"
expect_count 0 "$(awk -F'|' '$3 != "" { count++ } END { print count + 0 }' "$FAKE_STATE_DIR/calls")" "no work folder means no positional"

# 9. A bad height or timeout is refused before any render.
new_case
run_sweep --raul "$BIN/raul" --height 0
expect_rc 2 "zero height"
expect_contains "$STDERR" 'positive number' "zero height is named"
expect_missing "$FAKE_STATE_DIR/calls" "zero height runs no render"

new_case
run_sweep --raul "$BIN/raul" --height 1001
expect_rc 2 "over-limit height"
expect_contains "$STDERR" 'positive number' "over-limit height is named"
expect_missing "$FAKE_STATE_DIR/calls" "over-limit height runs no render"

new_case
run_sweep --raul "$BIN/raul" --height x
expect_rc 2 "non-numeric height"
expect_contains "$STDERR" 'not a number' "non-numeric height is named"
expect_missing "$FAKE_STATE_DIR/calls" "non-numeric height runs no render"

new_case
run_sweep --raul "$BIN/raul" --timeout 0
expect_rc 2 "zero timeout"
expect_contains "$STDERR" 'positive number of seconds' "zero timeout is named"
expect_missing "$FAKE_STATE_DIR/calls" "zero timeout runs no render"

# 10. An unknown flag is refused, and --help reports the range and the flags.
new_case
run_sweep --raul "$BIN/raul" --bogus
expect_rc 2 "unknown flag"
expect_contains "$STDERR" 'unrecognized arguments' "unknown flag is named"

new_case
run_sweep --help
expect_rc 0 "help"
expect_contains "$STDOUT" '40 to 120' "help names the range"
expect_contains "$STDOUT" '--icons' "help names the icons flag"
expect_contains "$STDOUT" '--work' "help names the work flag"
expect_contains "$STDOUT" '--out' "help names the output flag"
expect_contains "$STDOUT" '--timeout' "help names the timeout flag"

# 11. The column table is the one its rules generate: the committed table
# passes the check, a hand-edited range fails it, and --write regenerates the
# committed bytes.
GENERATE="$HERE/generate-terminal-columns.py"
run_generate() {
  bounded python3 "$@" >"$STDOUT" 2>"$STDERR"
  RC=$?
  if ((RC == 124)); then
    bad "generator case exceeded ${CASE_TIMEOUT}s wall-clock bound"
  fi
}

new_case
run_generate "$GENERATE" --check
expect_rc 0 "column table agrees with its rules"
expect_contains "$STDOUT" 'ranges agree with the rules' "the check counts the ranges"

new_case
cp "$GENERATE" "$HERE/terminal-columns.txt" "$FAKE_STATE_DIR/"
edit_file 's/^0000-0008 0$/0000-0008 2/' "$FAKE_STATE_DIR/terminal-columns.txt"
run_generate "$FAKE_STATE_DIR/generate-terminal-columns.py" --check
expect_rc 1 "a hand-edited range"
expect_contains "$STDERR" 'is not what its rules generate' "the edited range is named"
run_generate "$FAKE_STATE_DIR/generate-terminal-columns.py" --write
expect_rc 0 "the generator rewrites the ranges"
run_generate "$FAKE_STATE_DIR/generate-terminal-columns.py" --check
expect_rc 0 "the rewritten table agrees"
if cmp -s "$HERE/terminal-columns.txt" "$FAKE_STATE_DIR/terminal-columns.txt"; then
  ok
else
  bad "the generator does not reproduce the committed table byte for byte"
fi

# 12. The rules are the source: a rule edited in the table without
# regenerating the ranges fails the check, and so does a default the range
# readers do not take.
new_case
cp "$GENERATE" "$HERE/terminal-columns.txt" "$FAKE_STATE_DIR/"
edit_file 's/^rule wide-and-fullwidth 2 east-asian-width W F$/rule wide-and-fullwidth 2 east-asian-width W/' \
  "$FAKE_STATE_DIR/terminal-columns.txt"
run_generate "$FAKE_STATE_DIR/generate-terminal-columns.py" --check
expect_rc 1 "a rule edited in the table"
expect_contains "$STDERR" 'is not what its rules generate' "the edited rule is named"

new_case
cp "$GENERATE" "$HERE/terminal-columns.txt" "$FAKE_STATE_DIR/"
edit_file 's/^rule default 1$/rule default 2/' "$FAKE_STATE_DIR/terminal-columns.txt"
run_generate "$FAKE_STATE_DIR/generate-terminal-columns.py" --check
expect_rc 1 "a default rule the readers do not take"
expect_contains "$STDERR" 'default rule says 2' "the default rule is read"

# 13. A range planted outside the range block is read by the sweep and the
# Rust check, so the probe must fail on it too.
new_case
cp "$GENERATE" "$HERE/terminal-columns.txt" "$FAKE_STATE_DIR/"
printf '0061-0061 2\n' >>"$FAKE_STATE_DIR/terminal-columns.txt"
run_generate "$FAKE_STATE_DIR/generate-terminal-columns.py" --check
expect_rc 1 "a range outside the range block"
expect_contains "$STDERR" 'range outside the range block' "the stray range is named"

printf 'pty-sweep: %d passed, %d failed\n' "$PASS" "$FAIL"
((FAIL == 0))
