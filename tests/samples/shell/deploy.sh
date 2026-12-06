#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
set -eu
name="${1:-world}"
printf 'hello, %s\n' "$name"
