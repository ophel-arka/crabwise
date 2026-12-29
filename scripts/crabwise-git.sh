#!/bin/sh
# Run with sh on Linux or Git Bash on Windows. Do not select a default tool.
set -eu
fail() { printf '%s\n' "$*" >&2; exit 2; }
usage='Usage: sh crabwise-git.sh [preview|enable|disable] [--local|--global]'
action=${1:-preview}
scope=${2:---local}
[ "$#" -le 2 ] || fail "$usage"
case "$action" in preview|enable|disable) ;; *) fail "$usage" ;; esac
case "$scope" in --local|--global) ;; *) fail "$usage" ;; esac
dir=$(CDPATH= cd -P -- "$(dirname -- "$0")" && pwd -P)
if [ -f "$dir/crabwise.exe" ] && command -v cygpath >/dev/null 2>&1; then
    exe=$(cygpath -am "$dir/crabwise.exe")
elif [ -f "$dir/crabwise" ]; then
    exe="$dir/crabwise"
else
    exe=/usr/bin/crabwise
fi
[ -f "$exe" ] && [ -x "$exe" ] || fail "Install Crabwise desktop or place this script beside it."
# Quote for the shell used by Git, including spaces, dollar signs and apostrophes.
quoted=$(git rev-parse --sq-quote "$exe")
quoted=${quoted# }
diff_cmd="$quoted"' -- "$LOCAL" "$REMOTE"'
merge_cmd="$quoted"' --git-mergetool --base "$BASE" -o "$MERGED" -- "$LOCAL" "$REMOTE"'
d=difftool.crabwise-portable.cmd
m=mergetool.crabwise-portable.cmd
t=mergetool.crabwise-portable.trustExitCode

printf 'Git %s\n%s = %s\n%s = %s\n%s = true\n' "$scope" "$d" "$diff_cmd" "$m" "$merge_cmd" "$t"
[ "$action" != preview ] || exit 0
if [ "$scope" = --local ]; then
    git rev-parse --git-dir >/dev/null || fail "Run inside a Git repository."
fi
config() { git config "$scope" --no-includes "$@"; }
matches() {
    [ "$(config --get-all "$d")" = "$diff_cmd" ] &&
    [ "$(config --get-all "$m")" = "$merge_cmd" ] &&
    [ "$(config --get-all "$t")" = true ]
}
unset_exact() { config --fixed-value --unset "$1" "$2"; }
if [ "$action" = disable ]; then
    matches || fail "Different or missing configuration. No keys removed."
    unset_exact "$t" true
    unset_exact "$m" "$merge_cmd"
    unset_exact "$d" "$diff_cmd"
    exit 0
fi
if matches; then
    printf '%s\n' 'Already configured.'
    exit 0
fi
# Do not replace an existing entry, even if it is inherited from another scope.
for key in "$d" "$m" "$t"; do
    if git config --get-all "$key" >/dev/null || config --get-all "$key" >/dev/null; then
        fail "Existing $key. No keys added."
    fi
done
# Trust the process exit code only after both commands have been installed.
config --add "$d" "$diff_cmd"
if ! config --add "$m" "$merge_cmd"; then
    unset_exact "$d" "$diff_cmd"
    fail "Could not install merge command."
fi
if ! config --add "$t" true; then
    unset_exact "$m" "$merge_cmd"
    unset_exact "$d" "$diff_cmd"
    fail "Could not enable exit status verification."
fi
printf '%s\n' 'Use git difftool -t crabwise-portable or git mergetool -t crabwise-portable.'
