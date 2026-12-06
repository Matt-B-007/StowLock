// SPDX-License-Identifier: GPL-3.0-or-later
import { expect, test } from "bun:test";
import { add } from "./calc.ts";

test("adds", () => {
  expect(add(2, 3)).toBe(5);
});
