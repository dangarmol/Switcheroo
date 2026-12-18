#!/bin/sh
# Runs a release binary the way a user would, with no Rust toolchain around:
# it starts, prints the version from Cargo.toml and its completion script,
# and on Linux it also saves and switches sessions in a throwaway home.
# macOS keeps sessions' secrets in the Keychain, so there it stops early.
#
# Usage: tests/release-smoke.sh <switcheroo binary> <expected version>
# Plain sh, so it runs on Alpine and other minimal images. CI runs it.
set -eu

bin=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
version=$2
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
export HOME="$home" XDG_CONFIG_HOME="$home/.config"
unset CLAUDE_CONFIG_DIR

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

[ "$("$bin" --version)" = "switcheroo $version" ] ||
    fail "--version printed '$("$bin" --version)', expected 'switcheroo $version'"
COMPLETE=bash "$bin" | grep -q 'complete' || fail "no bash completion script"

if [ "$(uname -s)" = Linux ]; then
    mkdir -p "$HOME/.claude"
    echo '{"oauthAccount":{"emailAddress":"me@example.com"}}' >"$HOME/.claude.json"
    "$bin" setup personal >/dev/null
    "$bin" new work >/dev/null
    [ "$("$bin" current)" = work ] || fail "'new work' did not make work live"
    "$bin" load personal >/dev/null
    [ "$("$bin" current)" = personal ] || fail "'load personal' did not make personal live"
    "$bin" list | grep -q work || fail "'list' does not show work"
fi

echo "ok: $bin $version"
