<?php
// SPDX-License-Identifier: GPL-3.0-or-later
require __DIR__ . '/../vendor/autoload.php';

use Sample\Calc;

if (Calc::add(2, 3) !== 5) {
    fwrite(STDERR, "add failed\n");
    exit(1);
}
echo "OK (1 test, 1 assertion)\n";
