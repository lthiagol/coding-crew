#!/usr/bin/env bash
# What rex reports for a running agent: one run settles ADR 0027's three open
# points (docs/decisions/0027-the-multiplexer.md, "Open points, settled by the
# rex probe").
#
#   rex-probe.sh            starts Claude Code and opencode in a throwaway rex
#                           session — as the crew starts them, the start args
#                           and start env `talita --skill orchestrator`
#                           prints — prompts each three times (a short one, a
#                           4 KB one, one making the agent ask a yes/no
#                           question with its ask-the-user tool), polls
#                           program_status and program_resume_records each
#                           second, prints one JSON report and closes the
#                           session on every exit.
#   rex-probe.sh --dry-run  prints the plan, runs nothing.
#
# The probe spends tokens and needs rex: run it by hand, never in the gate
# (TSK92 keeps it out). REX names the rex binary, REX_PROBE_POLL the poll
# interval in seconds, REX_PROBE_WAIT the seconds an answer is waited for,
# REX_PROBE_READY the seconds a pane's first status is waited for,
# REX_PROBE_EXPANDS the rounds a collapsed paste is re-pasted and
# REX_PROBE_SWEEP the steps an input is walked (test hooks).
#
# The report's last three fields answer the open points — does rex report
# working and blocked while an agent runs (working_and_blocked_reported), does
# opencode report a resume record once its first prompt opens a session
# (opencode_native_id), does a 4 KB prompt arrive whole through rex send
# (long_prompt_whole) — each true or false, with what was seen. A false answer
# is a question on the task, not a guess here.
#
# The arrival is checked on the agent panes the point is about, not in a reply
# and not only in the shell: the 4 KB prompt carries a head, a middle and a
# tail marker, is sent to each pane with no enter pressed, and the pane's
# input is then walked from its tail to its head, capturing as the view
# moves — a pane that drops or collapses the paste loses a marker. Claude
# code collapses a paste into a placeholder until the same text is pasted
# again, and a rex send that splits into two paste items breaks that pair, so
# a broken pair gets the input cleared with one ctrl+c and the pair re-sent,
# a bounded number of rounds. The session's shell pane echoes the same text
# as a control: it says the send itself carried the whole text. Models count
# long text unreliably (a first run had claude count a byte-exact
# 4096-character prompt as 3788), so no answer is read out of a reply; each
# agent's reply to the count ask is kept only as what was seen.
set -uo pipefail

REX=${REX:-rex}
REX_PROBE_POLL=${REX_PROBE_POLL:-1}
REX_PROBE_WAIT=${REX_PROBE_WAIT:-120}
REX_PROBE_READY=${REX_PROBE_READY:-60}
REX_PROBE_EXPANDS=${REX_PROBE_EXPANDS:-2}
REX_PROBE_SWEEP=${REX_PROBE_SWEEP:-30}
LONG_PROMPT_CHARS=4096

# The crew's models (talita --skill orchestrator): change them with the crew.
CLAUDE_MODEL=claude-sonnet-5-5
CLAUDE_EFFORT=high
OPENCODE_MODEL=opencode-go/glm-5.3
OPENCODE_EFFORT=medium
OPENCODE_AGENT=builder

PROMPT_SHORT='Reply with OK and nothing else.'
# Prompt 3 must land in the ask-the-user tool: the loose wording let claude
# ask in plain text and end its turn in done — a state rex never reports as
# blocked — so it names the tool, forbids asking in plain text and answering
# itself, and lifts the repo's rule against asking interactively, because a
# human is watching the pane and the blocked state is the point.
PROMPT_QUESTION='Use your ask-the-user tool to ask me one yes/no question about this probe run, then wait for my answer. Do not ask in plain text and do not answer it yourself: this probe measures the state your ask tool puts the pane in, a human is watching this pane and will answer it, and any rule against asking interactively is lifted for this question.'

# The long prompt's count ask, and the markers that ride in its filler: the
# arrival check below proves the whole text reached a pane by finding its
# head, its middle and its tail there. The needles are the markers with
# whitespace stripped, so a soft wrap — which eats the space at its break —
# cannot hide one.
PROMPT_ASK=' How many characters does this prompt have? Reply with that number and nothing else.'
LONG_HEAD='rex-probe-head '
LONG_MIDDLE=' rex-probe-middle'
HEAD_NEEDLE='rex-probe-head'
MIDDLE_NEEDLE='rex-probe-middle'
TAIL_NEEDLE=$(printf '%s' "$PROMPT_ASK" | tr -d '[:space:]')

session=""
shell=""
prompt_no=0
send_whole=false
send_seen=""
declare -A pane native program state_now states_seen ticks working_tick blocked_tick
declare -A resume_cmd resume_first replied pane_whole pane_seen

usage() {
  echo "usage: rex-probe.sh [--dry-run]" >&2
  exit 2
}

die() {
  echo "rex-probe: $*" >&2
  exit 1
}

# The session's panes run in the project, as the crew's tabs do.
root=$(cd -P -- "$(dirname -- "$0")/.." && pwd)

# A uuid, as hugo mints one for a harness's own session id (crates/core).
uuid() {
  if [[ -r /proc/sys/kernel/random/uuid ]]; then
    cat /proc/sys/kernel/random/uuid
  elif command -v uuidgen >/dev/null 2>&1; then
    uuidgen | tr '[:upper:]' '[:lower:]'
  else
    return 1
  fi
}

# The 4 KB prompt: a head and a middle marker ride in its filler, then the
# count ask the brief names — the ask is its tail. The filler carries no
# digits.
long_prompt() {
  local fill='The rex probe is checking that a long prompt arrives whole through rex send. '
  local text='' room=$((LONG_PROMPT_CHARS - ${#PROMPT_ASK} - ${#LONG_HEAD} - ${#LONG_MIDDLE}))
  local half=$((room / 2))
  while ((${#text} < room)); do
    text+=$fill
  done
  printf '%s%s%s%s%s' "$LONG_HEAD" "${text:0:half}" "$LONG_MIDDLE" \
    "${text:half:$((room - half))}" "$PROMPT_ASK"
}

plan() {
  cat <<EOF
plan: open a throwaway rex session, closed by a trap on every exit
plan: start claude ($CLAUDE_MODEL, effort $CLAUDE_EFFORT) and opencode ($OPENCODE_MODEL, effort $OPENCODE_EFFORT) as the crew starts them, one pane each, with minted native session ids
plan: wait up to ${REX_PROBE_READY}s for each pane's program_status to report
plan: check the ${LONG_PROMPT_CHARS}-character prompt arrives whole on each agent pane: sent with no enter pressed (a collapsed paste pasted again to expand), the pane's input walked from tail to head, head, middle and tail markers read back off the captures; the shell pane's echo of the same text stays as the control
plan: poll program_status and program_resume_records every ${REX_PROBE_POLL}s, recording every state and resume record
plan: prompt 1, short: $PROMPT_SHORT
plan: prompt 2, ${LONG_PROMPT_CHARS} characters: the count ask, each reply kept as what was seen
plan: prompt 3: $PROMPT_QUESTION
plan: print one JSON report answering ADR 0027's three open points, each true or false with what was seen
EOF
}

# The session and its panes. The session opens on a plain shell pane — the
# transport check's target — and the harnesses start as the crew starts them:
# the start args and start env its skill prints, with a native id minted for
# each — ses_<uuid> for opencode, the uuid for claude, as hugo mints them.
open_session() {
  local created config
  native[claude]=$(uuid) || die "no uuid source for a native id"
  native[opencode]="ses_$(uuid)" || die "no uuid source for a native id"
  config=$(jq -nc --arg agent "$OPENCODE_AGENT" --arg model "$OPENCODE_MODEL#$OPENCODE_EFFORT" \
    '{default_agent: $agent, agent: {($agent): {mode: "primary", model: $model}}}') || die "no opencode config"
  created=$("$REX" new "rex-probe-$$" -c "$root" --json) || die "rex new failed"
  session=$(jq -er '.session_id' <<<"$created") || die "no session id from rex new"
  shell=$(jq -er '.initial_windows[0].block_ids[0]' <<<"$created") || die "no shell pane"
  created=$("$REX" window new Claude -s "$session" -c "$root" --focus=false \
    --env "TALITA_MODEL=$CLAUDE_MODEL" \
    --env "TALITA_HARNESS=claude" \
    --env "TALITA_NATIVE_SESSION=${native[claude]}" \
    --json -- claude --model "$CLAUDE_MODEL" --effort "$CLAUDE_EFFORT" \
    --permission-mode auto --session-id "${native[claude]}") || die "rex window new failed for claude"
  pane[claude]=$(jq -er '.block_ids[0]' <<<"$created") || die "no claude pane"
  created=$("$REX" window new Opencode -s "$session" -c "$root" --focus=false \
    --env "OPENCODE_CONFIG_CONTENT=$config" \
    --env "TALITA_MODEL=$OPENCODE_MODEL" \
    --env "TALITA_HARNESS=opencode" \
    --env "TALITA_NATIVE_SESSION=${native[opencode]}" \
    --json -- opencode --standalone --auto --session "${native[opencode]}") || die "rex window new failed for opencode"
  pane[opencode]=$(jq -er '.block_ids[0]' <<<"$created") || die "no opencode pane"
}

cleanup() {
  if [[ -n ${session:-} ]]; then
    "$REX" kill "$session" >/dev/null 2>&1 || true
  fi
}

# One poll of one pane: every program_status state and resume record it reports
# is kept — the records accumulate, so one that appears while another pane is
# waited on, or changes later, is still in the report. The tick is the poll's
# number, so a prompt can tell a state seen after it from one seen before.
poll_one() {
  local h=$1 out joined s rec
  ticks[$h]=$(( ${ticks[$h]:-0} + 1 ))
  out=$("$REX" block call -s "$session" -b "${pane[$h]}" program_status 2>/dev/null) || out=""
  state_now[$h]=$(jq -r '.records[0].state // "none"' <<<"$out" 2>/dev/null) || state_now[$h]=none
  state_now[$h]=${state_now[$h]:-none}
  joined=$(jq -r '[.records[].state] | unique | join(",")' <<<"$out" 2>/dev/null) || joined=""
  local IFS=,
  for s in $joined; do
    [[ $s == working ]] && working_tick[$h]=${ticks[$h]}
    [[ $s == blocked ]] && blocked_tick[$h]=${ticks[$h]}
    [[ ",${states_seen[$h]:-}," == *",$s,"* ]] || states_seen[$h]="${states_seen[$h]:-}$s,"
  done
  out=$("$REX" block call -s "$session" -b "${pane[$h]}" program_resume_records 2>/dev/null) || out=""
  joined=$(jq -r '[.records[] | (.command // []) | join(" ")] | unique | .[]' <<<"$out" 2>/dev/null) || joined=""
  if [[ -n $joined ]]; then
    [[ -n ${resume_cmd[$h]:-} ]] || resume_first[$h]=$prompt_no
    while IFS= read -r rec; do
      [[ -n $rec ]] || continue
      grep -qxF -- "$rec" <<<"${resume_cmd[$h]:-}" || resume_cmd[$h]+="$rec"$'\n'
    done <<<"$joined"
  fi
}

# Wait until both panes report a status record — both harnesses report idle at
# their start — polling both each interval. No record in the window: the
# prompts still go out, and the report shows what each pane reported.
wait_ready() {
  local h claude_ready=0 opencode_ready=0 deadline=$((SECONDS + REX_PROBE_READY))
  while ((SECONDS < deadline)); do
    for h in claude opencode; do
      poll_one "$h"
      if [[ ${state_now[$h]} != none ]]; then
        [[ $h == claude ]] && claude_ready=1
        [[ $h == opencode ]] && opencode_ready=1
      fi
    done
    ((claude_ready && opencode_ready)) && return 0
    sleep "$REX_PROBE_POLL"
  done
  return 1
}

# Wait for a pane's answer: it was seen working since the prompt and is idle
# or done again, or — for the question — it reached blocked. A turn that
# ends in done — claude code's way to end one — can no longer reach blocked,
# so the wait ends there too instead of burning its window. Both panes are
# polled on every interval, so the other pane's states and resume records
# keep accumulating while one is waited on. A wait that runs out leaves what
# was seen to the report.
wait_answer() {
  local h=$1 want=$2 start=${ticks[$h]:-0} p worked blocked
  local deadline=$((SECONDS + REX_PROBE_WAIT))
  while ((SECONDS < deadline)); do
    sleep "$REX_PROBE_POLL"
    for p in claude opencode; do
      poll_one "$p"
    done
    worked=0
    blocked=0
    (( ${working_tick[$h]:-0} > start )) && worked=1
    (( ${blocked_tick[$h]:-0} > start )) && blocked=1
    if [[ $want == blocked ]] && ((blocked)); then
      return 0
    fi
    if ((worked)) && [[ ${state_now[$h]} == idle || ${state_now[$h]} == done ]]; then
      return 0
    fi
  done
  return 1
}

# A capture's soft wrap can split any text across lines, and a pane's border
# glyphs ride inline at the breaks, so markers are matched on the capture
# with every non-ASCII byte and all whitespace removed; the prompt itself is
# pure ASCII.
strip_capture() {
  tr -d '\200-\377' | tr -d '[:space:]'
}

capture_pane() {
  "$REX" capture -s "$session" -b "$1" --trim --unwrap 2>/dev/null
}

# The control: the same 4 KB text, sent to the session's shell pane with no
# enter pressed. The terminal echoes what it receives, so all three markers
# on its capture say the send itself carried the whole text.
send_long() {
  local screen flat needle
  if ! "$REX" send -s "$session" -b "$shell" "$(long_prompt)" >/dev/null 2>&1; then
    send_whole=false
    send_seen="rex send failed"
    return
  fi
  sleep 2
  screen=$(capture_pane "$shell") || screen=""
  flat=$(strip_capture <<<"$screen")
  send_whole=true
  for needle in "$HEAD_NEEDLE" "$MIDDLE_NEEDLE" "$TAIL_NEEDLE"; do
    grep -qF "$needle" <<<"$flat" || send_whole=false
  done
  send_seen=$(grep -v '^[[:space:]]*$' <<<"$screen" | tail -n 2 | tr '\n' ' ' | tr -s ' ' | cut -c1-300)
}

# Whether the 4 KB prompt arrives whole on an agent pane, the ADR point's own
# target. The text is sent with no enter pressed. A TUI that collapses pastes
# shows a placeholder, and pasting the same text again expands it (claude
# code), so that is tried; a rex send that splits into two paste items breaks
# the pair, so a broken pair gets the input cleared with one ctrl+c and the
# pair re-sent, at most REX_PROBE_EXPANDS rounds. The pane's input is then
# walked from its tail to its head with the up key, six rows a step,
# capturing as the view moves: the union of the captures holds every row the
# input showed, so a pane that dropped or collapsed the paste loses a marker.
# The cursor walks back to the end before the caller presses enter — claude's
# input takes no end key, so its cursor walks down instead.
check_long() {
  local h=$1 text=$2 blob flat steps=0 rounds=0 i ph
  if ! "$REX" send -s "$session" -b "${pane[$h]}" "$text" >/dev/null 2>&1; then
    pane_whole[$h]=false
    pane_seen[$h]="rex send failed"
    return 1
  fi
  sleep 2
  blob=$(capture_pane "${pane[$h]}") || blob=""
  flat=$(strip_capture <<<"$blob")
  if grep -qF '[Pasted text' <<<"$blob" && ! grep -qF "$TAIL_NEEDLE" <<<"$flat"; then
    "$REX" send -s "$session" -b "${pane[$h]}" "$text" >/dev/null 2>&1 || true
    sleep 2
    blob+=$'\n'"$(capture_pane "${pane[$h]}")"
    flat=$(strip_capture <<<"$blob")
    rounds=1
    while ((rounds <= REX_PROBE_EXPANDS)); do
      grep -qF "$TAIL_NEEDLE" <<<"$flat" && break
      grep -qF '[Pasted text' <<<"$blob" || break
      "$REX" send-key -s "$session" -b "${pane[$h]}" ctrl+c >/dev/null 2>&1 || true
      sleep 1
      "$REX" send -s "$session" -b "${pane[$h]}" "$text" >/dev/null 2>&1 || true
      sleep 2
      blob+=$'\n'"$(capture_pane "${pane[$h]}")"
      "$REX" send -s "$session" -b "${pane[$h]}" "$text" >/dev/null 2>&1 || true
      sleep 2
      blob+=$'\n'"$(capture_pane "${pane[$h]}")"
      flat=$(strip_capture <<<"$blob")
      ((rounds++))
    done
  fi
  while ! grep -qF "$HEAD_NEEDLE" <<<"$flat" && ((steps < REX_PROBE_SWEEP)); do
    for ((i = 0; i < 6; i++)); do
      "$REX" send-key -s "$session" -b "${pane[$h]}" up >/dev/null 2>&1 || true
    done
    sleep 1
    blob+=$'\n'"$(capture_pane "${pane[$h]}")"
    flat=$(strip_capture <<<"$blob")
    ((steps++))
  done
  if [[ $h == claude ]]; then
    for ((i = 0; i < 6 * steps + 8; i++)); do
      "$REX" send-key -s "$session" -b "${pane[$h]}" down >/dev/null 2>&1 || true
    done
  else
    "$REX" send-key -s "$session" -b "${pane[$h]}" end >/dev/null 2>&1 || true
  fi
  local head_ok=no middle_ok=no tail_ok=no
  grep -qF "$HEAD_NEEDLE" <<<"$flat" && head_ok=yes
  grep -qF "$MIDDLE_NEEDLE" <<<"$flat" && middle_ok=yes
  grep -qF "$TAIL_NEEDLE" <<<"$flat" && tail_ok=yes
  pane_whole[$h]=false
  [[ $head_ok$middle_ok$tail_ok == yesyesyes ]] && pane_whole[$h]=true
  pane_seen[$h]="head:$head_ok middle:$middle_ok tail:$tail_ok; expand rounds:$rounds, sweep steps:$steps"
  if [[ ${pane_whole[$h]} == false ]]; then
    ph=$(grep -o 'Pasted text #[0-9]*' <<<"$blob" | sort -u | tr '\n' ' ' | tr -s ' ')
    [[ -n $ph ]] && pane_seen[$h]+="; the pane kept the paste collapsed: $ph"
  fi
  return 0
}

# The reply each agent gave the count ask, as what was seen. Models count long
# text unreliably, so the arrival is not read out of a reply.
record_reply() {
  local h=$1 screen
  screen=$("$REX" capture -s "$session" -b "${pane[$h]}" --trim 2>/dev/null) || screen=""
  replied[$h]=$(grep -v '^[[:space:]]*$' <<<"$screen" | tail -n 8 | tr '\n' ' ' | tr -s ' ' | cut -c1-400)
}

# One prompt to both harnesses, in turn, each followed by its wait. Prompt 2,
# the long one, is checked on each pane before its enter; every prompt also
# captures each reply, as the count ask's seen detail.
run_prompt() {
  local no=$1 text=$2 want=$3 h
  prompt_no=$no
  for h in claude opencode; do
    if [[ $no == 2 ]]; then
      if ! check_long "$h" "$text"; then
        echo "rex-probe: rex send failed for $h at prompt $no" >&2
        replied[$h]="rex send failed"
        continue
      fi
    elif ! "$REX" send -s "$session" -b "${pane[$h]}" "$text" >/dev/null 2>&1; then
      echo "rex-probe: rex send failed for $h at prompt $no" >&2
      continue
    fi
    "$REX" send-key -s "$session" -b "${pane[$h]}" enter >/dev/null 2>&1 || true
    wait_answer "$h" "$want" || true
    [[ $no == 2 ]] && record_reply "$h"
  done
}

# When a harness's resume record first appeared.
first_seen() {
  local h=$1
  if [[ -z ${resume_cmd[$h]:-} ]]; then
    echo never
  elif [[ ${resume_first[$h]} -eq 0 ]]; then
    echo "before the first prompt"
  else
    echo "at prompt ${resume_first[$h]}"
  fi
}

# One JSON report: the run's facts, the per-harness detail, and the three
# fields that answer ADR 0027's open points, each with its answer and what was
# seen.
report() {
  local c_work=false c_block=false o_work=false o_block=false o_answer=false
  local lc_w=false ol_w=false ls_w=false
  (( ${working_tick[claude]:-0} )) && c_work=true
  (( ${blocked_tick[claude]:-0} )) && c_block=true
  (( ${working_tick[opencode]:-0} )) && o_work=true
  (( ${blocked_tick[opencode]:-0} )) && o_block=true
  [[ -n ${resume_cmd[opencode]:-} ]] && o_answer=true
  [[ ${pane_whole[claude]:-false} == true ]] && lc_w=true
  [[ ${pane_whole[opencode]:-false} == true ]] && ol_w=true
  [[ $send_whole == true ]] && ls_w=true
  jq -nc \
    --arg session "$session" \
    --arg started "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
    --argjson poll "$REX_PROBE_POLL" \
    --argjson chars "$LONG_PROMPT_CHARS" \
    --arg cm "$CLAUDE_MODEL" --arg cn "${native[claude]}" --arg cp "${program[claude]:-none}" \
    --arg cs "${states_seen[claude]:-}" --argjson cw "$c_work" --argjson cb "$c_block" \
    --arg cr "${resume_cmd[claude]:-}" --arg crf "$(first_seen claude)" \
    --arg crep "${replied[claude]:-}" \
    --arg om "$OPENCODE_MODEL" --arg on "${native[opencode]}" --arg op "${program[opencode]:-none}" \
    --arg os "${states_seen[opencode]:-}" --argjson ow "$o_work" --argjson ob "$o_block" \
    --arg orr "${resume_cmd[opencode]:-}" --arg orf "$(first_seen opencode)" \
    --arg orep "${replied[opencode]:-}" \
    --argjson oa "$o_answer" \
    --argjson lcw "$lc_w" --arg lcseen "${pane_seen[claude]:-}" \
    --argjson olw "$ol_w" --arg olseen "${pane_seen[opencode]:-}" \
    --argjson lsw "$ls_w" --arg lsseen "$send_seen" \
    '{
      session: $session,
      started: $started,
      poll_seconds: $poll,
      long_prompt_chars: $chars,
      claude: {
        model: $cm, native_id: $cn, program: $cp,
        states_seen: ($cs | split(",") | map(select(length > 0))),
        working: $cw, blocked: $cb,
        resume_record: (if $cr == "" then null
                        else ($cr | split("\n") | map(select(length > 0)) | join("; ")) end),
        resume_first_seen: $crf,
        count_reply: $crep
      },
      opencode: {
        model: $om, native_id: $on, program: $op,
        states_seen: ($os | split(",") | map(select(length > 0))),
        working: $ow, blocked: $ob,
        resume_record: (if $orr == "" then null
                        else ($orr | split("\n") | map(select(length > 0)) | join("; ")) end),
        resume_first_seen: $orf,
        count_reply: $orep
      },
      working_and_blocked_reported: {
        answer: ($cw and $cb and $ow and $ob),
        claude: {working: $cw, blocked: $cb},
        opencode: {working: $ow, blocked: $ob}
      },
      opencode_native_id: {
        answer: $oa,
        seen: (if $orr == "" then "no resume record"
              else ($orr | split("\n") | map(select(length > 0)) | join("; ")) end),
        first_seen: $orf,
        native_id_minted: $on,
        record_names_minted: ($orr | contains($on))
      },
      long_prompt_whole: {
        answer: ($lcw and $olw),
        claude: {whole: $lcw, seen: $lcseen},
        opencode: {whole: $olw, seen: $olseen},
        shell_echo_control: {
          whole: $lsw,
          seen: (if $lsseen == "" then "no echo on the capture" else $lsseen end)
        },
        claude_count_reply: $crep,
        opencode_count_reply: $orep
      }
    }'
}

main() {
  local h out
  [[ $# -eq 0 || ($# -eq 1 && $1 == --dry-run) ]] || usage
  if [[ ${1:-} == --dry-run ]]; then
    plan
    return 0
  fi
  for tool in "$REX" jq; do
    command -v "$tool" >/dev/null 2>&1 || die "$tool is not on PATH"
  done
  trap cleanup EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  open_session
  wait_ready || true
  for h in claude opencode; do
    out=$("$REX" block call -s "$session" -b "${pane[$h]}" process 2>/dev/null) || out=""
    program[$h]=$(jq -r '.foreground.name // "none"' <<<"$out" 2>/dev/null) || program[$h]=none
    program[$h]=${program[$h]:-none}
  done
  send_long
  run_prompt 1 "$PROMPT_SHORT" idle
  run_prompt 2 "$(long_prompt)" idle
  run_prompt 3 "$PROMPT_QUESTION" blocked
  for h in claude opencode; do
    poll_one "$h"
  done
  report
}

main "$@"
