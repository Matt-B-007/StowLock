#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Signing for StowLock releases (minisign). One command for the release
# workflow and for the dry run CI does on every push, so a broken signing
# step shows up on an ordinary push, not on release day.
#
#   sh scripts/sign.sh check-secret      is MINISIGN_SECRET_KEY shaped right?
#   sh scripts/sign.sh sign TAG FILE...  sign with MINISIGN_SECRET_KEY
#   sh scripts/sign.sh verify FILE...    check FILE.minisig against the
#                                        built-in public keys (either one)
#   sh scripts/sign.sh dry-run           all of the above with a throwaway key
#
# The work is in Rust: xtask/src/main.rs (cargo xtask sign). The secret key
# is only ever read from the environment, written to a private temporary
# file while signing, and deleted. It is never printed.

set -eu
cd "$(dirname "$0")/.."
exec cargo xtask sign "$@"
