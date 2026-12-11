#!/usr/bin/env bash
# PreToolUse guard for Bash: refuses the commands AGENTS.md's lessons forbid.
# Exit 2 blocks the call and shows stderr to the agent.
# Quoted text is stripped before the patterns run: the content of a
# single-quoted span and of a heredoc body under a quoted delimiter is literal
# and goes entirely, so a boundary character inside a commit message or a
# --action text no longer makes the words after it look like a command.
# Double-quoted text and a heredoc body under a bare delimiter still expand, so
# a $( ) or a backtick inside them is kept as written and the words in it are
# still a command. An unterminated quote or heredoc is matched as written.
# After that, a pattern matches only where the words are a command: at the
# start of the command string, after ; & | ( or a newline, or inside $( ) or
# backticks, behind any number of environment assignments and the prefix words
# sudo, command, exec, env and time. The same words inside an argument (a
# commit message, a --action text) are not a command and pass.
strip=$(cat <<'PY'
import json, sys

# A boundary character inside text the shell expands: it cannot start a
# command there, so it becomes a space.
NEUTRAL = ";&|(\n"

def skip_quoted(t, i):
    """t[i] is a quote; the index after its closing quote, or None."""
    q = t[i]
    j = i + 1
    while j < len(t):
        if q == '"' and t[j] == "\\" and j + 1 < len(t):
            j += 2
            continue
        if t[j] == q:
            return j + 1
        j += 1
    return None

def subst_end(t, i):
    """t[i] is the ( of a substitution; the index after its matching ), or None."""
    depth = 0
    while i < len(t):
        c = t[i]
        if c == "(":
            depth += 1
            i += 1
        elif c == ")":
            depth -= 1
            i += 1
            if depth == 0:
                return i
        elif c in "'\"":
            i = skip_quoted(t, i)
            if i is None:
                return None
        else:
            i += 1
    return None

def expanding(t, i, stop):
    """Text the shell still expands: a double-quoted span (stop is its quote)
    or a heredoc body line (stop is None). A substitution is kept as written;
    every other boundary character becomes a space. (text, index), or None when
    something never closes."""
    out = []
    while i < len(t):
        c = t[i]
        if c == stop:
            return "".join(out), i + 1
        if c == "\\" and stop == '"' and t[i + 1:i + 2] in ("$", "`", '"', "\\", "\n"):
            out.append(t[i:i + 2])
            i += 2
        elif c == "$" and t[i + 1:i + 2] == "(":
            j = subst_end(t, i + 1)
            if j is None:
                return None
            out.append(t[i:j])
            i = j
        elif c == "`":
            j = t.find("`", i + 1)
            if j < 0:
                return None
            out.append(t[i:j + 1])
            i = j + 1
        else:
            out.append(" " if c in NEUTRAL else c)
            i += 1
    return None if stop else ("".join(out), i)

def heredoc(t, k):
    """t[k:] follows <<. (delimiter, strip_tabs, literal, index after it), None
    when the delimiter's quote never closes, False when there is no delimiter."""
    strip_tabs = t[k:k + 1] == "-"
    if strip_tabs:
        k += 1
    if t[k:k + 1] in ("'", '"'):
        j = skip_quoted(t, k)
        return None if j is None else (t[k + 1:j - 1], strip_tabs, True, j)
    if t[k:k + 1] == "\\":
        k += 1
        j = k
        while j < len(t) and t[j] not in " \t\n;&|<>()'\"`":
            j += 1
        return (t[k:j], strip_tabs, True, j) if j > k else False
    j = k
    while j < len(t) and t[j] not in " \t\n;&|<>()'\"`":
        j += 1
    return (t[k:j], strip_tabs, False, j) if j > k else False

def body(t, i, delim, strip_tabs, literal):
    """t[i] starts a heredoc body line. (text, index after the terminator
    line), or None when the terminator never comes."""
    out = []
    while True:
        j = t.find("\n", i)
        line = t[i:] if j < 0 else t[i:j]
        if (line.lstrip("\t") if strip_tabs else line) == delim:
            return (" " if literal else " ".join(out)), (len(t) if j < 0 else j + 1)
        if j < 0:
            return None
        if literal:
            out.append(" ")
        else:
            r = expanding(line, 0, None)
            if r is None:
                return None
            out.append(r[0])
        i = j + 1

def strip(t):
    out = []
    i = 0
    pend = []
    while i < len(t):
        c = t[i]
        if c == "\\" and i + 1 < len(t):
            out.append(t[i:i + 2])
            i += 2
        elif c == "'":
            j = skip_quoted(t, i)
            if j is None:
                return None
            out.append("''")
            i = j
        elif c == '"':
            r = expanding(t, i + 1, '"')
            if r is None:
                return None
            out.append('"' + r[0] + '"')
            i = r[1]
        elif t.startswith("<<", i) and not t.startswith("<<<", i):
            d = heredoc(t, i + 2)
            if d is None:
                return None
            if d is False:
                out.append(c)
                i += 1
                continue
            pend.append(d[:3])
            out.append(t[i:d[3]])
            i = d[3]
        elif c == "\n" and pend:
            out.append(" ")
            i += 1
            while pend:
                r = body(t, i, *pend.pop(0))
                if r is None:
                    return None
                out.append(r[0])
                i = r[1]
            # What follows the last terminator starts a line again.
            out.append("\n")
        else:
            out.append(c)
            i += 1
    return "".join(out)

cmd = json.load(sys.stdin).get("tool_input", {}).get("command", "")
try:
    kept = strip(cmd)
except Exception:
    # Stripping must never turn the guard off: match the command as written.
    kept = None
print(cmd if kept is None else kept)
PY
)
cmd=$(python3 -c "$strip")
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
