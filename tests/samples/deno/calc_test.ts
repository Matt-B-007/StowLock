// SPDX-License-Identifier: GPL-3.0-or-later
import { add } from "./calc.ts";

Deno.test("adds", () => {
  if (add(2, 3) !== 5) throw new Error("add failed");
});
