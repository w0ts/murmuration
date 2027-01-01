// Over the cable the page offers no shared folder, whatever it is called there: node --test os/plugins/airdrop/cable.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const page = readFileSync(new URL("src/home.js", import.meta.url), "utf8");
const over_cable = new Function("root", `${page.match(/^const cable = .*$/m)[0]}\nreturn cable;`);

test("the goggles say whether it is there: a number can be anywhere", () => {
  assert.equal(over_cable({ dataset: { token: "x", cable: "" } }), true);
  assert.equal(over_cable({ dataset: { token: "x" } }), false);
});
