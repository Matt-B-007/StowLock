// SPDX-License-Identifier: GPL-3.0-or-later
#include <cstdlib>
static int add(int a, int b) { return a + b; }
int main() { return add(2, 3) == 5 ? EXIT_SUCCESS : EXIT_FAILURE; }
