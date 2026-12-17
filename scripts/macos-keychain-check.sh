#!/usr/bin/env bash
# Real macOS check: the release binary against the real `security` tool and
# login keychain, using a throwaway account name so Claude Code's own item is
# never touched. Prints PASS/FAIL per step and removes the throwaway item.
#
# Usage: cargo build --release && scripts/macos-keychain-check.sh target/release/switcheroo
set -uo pipefail

bin=$1
svc="Claude Code-credentials"
real_user=$(id -un)
test_user="switcheroo-test-$$"
work=$(mktemp -d)
real_home=$HOME
export HOME="$work/home" XDG_CONFIG_HOME="$work/xdg" USER="$test_user"
mkdir -p "$HOME/.claude" "$HOME/Library"
# `security` finds the login keychain through HOME: link it, or macOS offers to
# create a new default keychain.
ln -s "$real_home/Library/Keychains" "$HOME/Library/Keychains"
[ "$(security default-keychain | tr -d ' "')" = "$real_home/Library/Keychains/login.keychain-db" ] \
    || { echo "login keychain not found; stopping"; exit 1; }

cleanup() {
    security delete-generic-password -s "$svc" -a "$test_user" >/dev/null 2>&1
    rm -rf "$work"
}
trap cleanup EXIT

real_mdat() { security find-generic-password -s "$svc" -a "$real_user" 2>/dev/null | grep '"mdat"'; }
secret() { security find-generic-password -s "$svc" -a "$test_user" -w 2>/dev/null; }
check() { if [ "$2" = "$3" ]; then echo "PASS $1"; else echo "FAIL $1: got [$2], want [$3]"; fi; }
login() {
    security add-generic-password -U -s "$svc" -a "$test_user" -w "{\"claudeAiOauth\":{\"accessToken\":\"$1\"}}"
    echo "{\"oauthAccount\":{\"accountUuid\":\"uuid-$1\",\"emailAddress\":\"$1@example.com\"}}" > "$HOME/.claude.json"
}

before=$(real_mdat)

login personal
"$bin" setup personal >/dev/null
check "setup saves the keychain item" "$(cat "$XDG_CONFIG_HOME/switcheroo/sessions/personal/.credentials.json")" '{"claudeAiOauth":{"accessToken":"personal"}}'

"$bin" new work >/dev/null
check "new removes the keychain item" "$(secret || echo missing)" missing

login work
"$bin" load personal >/dev/null
check "load writes the saved item back" "$(secret)" '{"claudeAiOauth":{"accessToken":"personal"}}'

"$bin" load work >/dev/null
check "load back to the other session" "$(secret)" '{"claudeAiOauth":{"accessToken":"work"}}'

"$bin" list

check "Claude Code's own item untouched" "$(real_mdat)" "$before"
