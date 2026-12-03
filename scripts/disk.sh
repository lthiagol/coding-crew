#!/usr/bin/env bash
# Disk use of the build environment, and the removal of its incremental caches.
#
#   disk.sh report TARGET   read-only: the target dir and its profiles, the
#                           cargo registry and git caches, and the temp folder's
#                           space, inodes and leftover test folders.
#   disk.sh clean TARGET    removes TARGET/*/incremental and nothing else. Refuses
#                           a target that is not a cargo target dir, or that
#                           resolves to / or to $HOME.
#
# The cargo home is $CARGO_HOME, else $HOME/.cargo. The temp folder is $TMPDIR,
# else /tmp. A missing path prints "absent" and never fails the report. DISK_DF
# names the df that reads inodes (a test hook).
set -uo pipefail

usage() {
  echo "usage: disk.sh report|clean TARGET" >&2
  exit 2
}

# The human-readable size of a path, or absent when it is missing.
size_of() {
  local size=""
  if [[ -e $1 ]]; then
    size=$(du -sh -- "$1" 2>/dev/null | awk '{ print $1 }')
  fi
  echo "${size:-absent}"
}

row() {
  printf '  %-22s %s\n' "$1" "$2"
}

# The count of entries directly under a folder that match a name pattern.
leftover() {
  find "$1" -mindepth 1 -maxdepth 1 -name "$2" 2>/dev/null | awk 'END { print NR }'
}

# The inode use of a folder's filesystem, read from df -Pi by header name: GNU
# df names Inodes, IUsed and IUse%; BSD df names iused, ifree and %iused.
inode_use() {
  local out
  out=$("${DISK_DF:-df}" -Pi "$1" 2>/dev/null | awk '
    NR == 1 { for (i = 1; i <= NF; i++) col[tolower($i)] = i; next }
    NR == 2 && ("iused" in col) {
      if ("inodes" in col) total = $(col["inodes"])
      else total = $(col["iused"]) + $(col["ifree"])
      pct = ("iuse%" in col) ? $(col["iuse%"]) : $(col["%iused"])
      print $(col["iused"]) " used of " total " (" pct ")"
    }')
  echo "${out:-unknown}"
}

report() {
  local target=$1 cargo_home=${CARGO_HOME:-$HOME/.cargo} p name tmp=${TMPDIR:-/tmp}
  tmp=${tmp%/}

  echo "target: $target"
  row total "$(size_of "$target")"
  if [[ -d $target ]]; then
    for p in "$target"/*/; do
      [[ -d $p ]] || continue
      p=${p%/}
      name=${p#"$target"/}
      row "$name" "$(size_of "$p")"
      row "$name/incremental" "$(size_of "$p/incremental")"
    done
  fi

  echo "cargo: $cargo_home"
  row registry "$(size_of "$cargo_home/registry")"
  row git "$(size_of "$cargo_home/git")"

  echo "tmp: $tmp"
  if [[ -d $tmp ]]; then
    row space "$(df -Ph "$tmp" | awk 'NR == 2 { print $3 " used of " $2 " (" $5 ")" }')"
    row inodes "$(inode_use "$tmp")"
    row 'coding-crew-test.*' "$(leftover "$tmp" 'coding-crew-test.*')"
    row 'raul-pty-sweep-*' "$(leftover "$tmp" 'raul-pty-sweep-*')"
  else
    row space absent
    row inodes absent
  fi
}

# The canonical path of a folder, with links resolved.
physical() {
  (cd -P -- "$1" 2>/dev/null && pwd -P)
}

clean() {
  local target=$1 dir size resolved home
  local dirs=() failed=0

  if [[ ! -d $target ]]; then
    echo "nothing to remove: $target is absent"
    return 0
  fi
  resolved=$(physical "$target")
  home=""
  [[ -n ${HOME:-} ]] && home=$(physical "$HOME")
  if [[ $resolved == / || (-n $home && $resolved == "$home") ]]; then
    echo "disk.sh: refusing to clean $target: it resolves to $resolved" >&2
    return 2
  fi
  if [[ ! -f $target/CACHEDIR.TAG && ! -f $target/.rustc_info.json ]]; then
    echo "disk.sh: refusing to clean $target: not a cargo target dir (no CACHEDIR.TAG or .rustc_info.json)" >&2
    return 2
  fi
  for dir in "$target"/*/incremental; do
    if [[ -d $dir && ! -L $dir ]]; then
      dirs+=("$dir")
    fi
  done
  if ((${#dirs[@]} == 0)); then
    echo "nothing to remove: no incremental caches under $target"
    return 0
  fi

  size=$(du -ch -- "${dirs[@]}" 2>/dev/null | awk 'END { print $1 }')
  for dir in "${dirs[@]}"; do
    echo "removing $dir"
    rm -rf -- "${dir:?}" || failed=1
  done
  if ((failed)); then
    echo "disk.sh: could not remove every incremental cache; still on disk:" >&2
    for dir in "${dirs[@]}"; do
      if [[ -e $dir ]]; then
        printf '  %s %s\n' "$(size_of "$dir")" "$dir" >&2
      fi
    done
    return 1
  fi
  echo "freed $size from ${#dirs[@]} incremental cache(s)"
}

[[ $# -eq 2 ]] || usage
target=${2%/}
[[ -n $target ]] || {
  echo "disk.sh: the target dir is empty" >&2
  exit 2
}

case $1 in
  report) report "$target" ;;
  clean) clean "$target" ;;
  *) usage ;;
esac
