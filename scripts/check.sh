#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Every check StowLock's CI runs, in the same order, with the same flags.
# CI calls this and nothing else for checks, so a pass here means a pass on
# GitHub. Run it before every release zip:
#
#   sh scripts/check.sh            # everything, in order
#   sh scripts/check.sh test       # one section (CI runs them one by one)
#
# Sections: fmt clippy test build selftest shell sign
# The checks themselves are in Rust: xtask/src/main.rs (cargo xtask check).
# Exit codes: 0 = passed, 1 = a check failed, 2 = unknown section,
# 3 = only tools are missing (nothing was checked).

set -eu
cd "$(dirname "$0")/.."

if ! command -v cargo > /dev/null 2>&1; then
    echo "Missing tools (nothing was checked):"
    echo "  Install them with: sudo pacman -S --needed rustup"
    echo "  Then:"
    echo "  rustup default stable   (after installing rustup)"
    echo "  - cargo"
    exit 3
fi
exec cargo xtask check "$@"
