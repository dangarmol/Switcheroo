#!/usr/bin/env bash
# Checks Tab completion in real bash, zsh and fish, each set up exactly as the
# README says, in a throwaway home with two sessions.
#
# Usage: tests/shell-completion.sh <switcheroo binary>
# Needs bash, zsh and fish: `scripts/dev tests/shell-completion.sh target/debug/switcheroo`
# after `scripts/dev cargo build`. CI runs it too.
set -euo pipefail

bin_dir=$(cd "$(dirname "$1")" && pwd)
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
export HOME=$home XDG_CONFIG_HOME=$home/.config PATH="$bin_dir:$PATH"
unset CLAUDE_CONFIG_DIR

mkdir -p "$HOME/.claude" "$XDG_CONFIG_HOME/fish/completions"
echo '{}' >"$HOME/.claude.json"
switcheroo setup personal >/dev/null
switcheroo new work >/dev/null

# The README's setup, shell by shell.
cat >"$HOME/.bashrc" <<'EOF'
source <(COMPLETE=bash switcheroo)
EOF
cat >"$HOME/.zshrc" <<'EOF'
autoload -Uz compinit && compinit
source <(COMPLETE=zsh switcheroo)
EOF
COMPLETE=fish switcheroo >"$XDG_CONFIG_HOME/fish/completions/switcheroo.fish"

# Each prints the values the shell would offer for a command line, one per
# line, without their descriptions.

complete_bash() {
    bash -c '
        source ~/.bashrc
        function=$(complete -p switcheroo | grep -o -- "-F [^ ]*" | cut -d" " -f2)
        read -ra COMP_WORDS <<<"$1"
        [[ "$1" == *" " ]] && COMP_WORDS+=("")
        COMP_LINE=$1 COMP_POINT=${#1} COMP_CWORD=$((${#COMP_WORDS[@]} - 1)) COMP_TYPE=9
        "$function" switcheroo "${COMP_WORDS[COMP_CWORD]}" "${COMP_WORDS[COMP_CWORD - 1]}"
        printf "%s\n" "${COMPREPLY[@]}"
    ' bash "$1"
}

complete_zsh() {
    # zsh's completion widgets need a terminal, so call the function that
    # compinit registered for switcheroo, with what it hands to `_describe`.
    # No global rc files: Ubuntu's runs compinit for every user, macOS's
    # does not, and the README must work without it.
    zsh --no-globalrcs -i -c '
        function=$_comps[switcheroo]
        [[ -n $function ]] || { print -u2 "nothing registered for switcheroo"; exit 1 }
        _describe() { print -rl -- ${(P)${@[-1]}} }
        words=(${(z)1})
        [[ $1 == *" " ]] && words+=("")
        CURRENT=$#words
        $function | sed "s/:.*//"
    ' zsh "$1"
}

complete_fish() {
    fish -c 'complete -C $argv[1]' "$1" | cut -f1
}

failures=0

# Compares the values offered, options left out, with `expected`.
check() {
    local shell=$1 line=$2 expected=$3 actual
    actual=$("complete_$shell" "$line" | grep -v '^-' | sort | paste -sd' ' -) || true
    if [[ "$actual" == "$expected" ]]; then
        echo "ok    $shell: '$line' -> $actual"
    else
        echo "FAIL  $shell: '$line' -> '$actual', expected '$expected'"
        failures=$((failures + 1))
    fi
}

# Checks that `value` is among the values offered.
check_offers() {
    local shell=$1 line=$2 value=$3
    if "complete_$shell" "$line" | grep -qxF -- "$value"; then
        echo "ok    $shell: '$line' offers $value"
    else
        echo "FAIL  $shell: '$line' does not offer $value"
        failures=$((failures + 1))
    fi
}

for shell in bash zsh fish; do
    check "$shell" "switcheroo lo" "load"
    check "$shell" "switcheroo load " "personal work"
    check "$shell" "switcheroo remove w" "work"
    check_offers "$shell" "switcheroo new x --s" "--selfhosted"
done
# Bash splits words at `=`, which the stand-in above does not copy.
for shell in zsh fish; do
    check_offers "$shell" "switcheroo new x --byok=" "--byok=deepseek"
done

if ((failures > 0)); then
    echo "$failures check(s) failed"
    exit 1
fi
echo "all checks passed"
