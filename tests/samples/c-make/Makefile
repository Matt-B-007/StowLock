# SPDX-License-Identifier: GPL-3.0-or-later
CC ?= cc
all: add
add: add.c
	$(CC) -Wall -o add add.c
test: add
	./add 2 3 | grep -qx 5
