// The line at the bottom of Settings: whose help it is, and that no row has it, too: node --test os/plugins/airdrop/help-line.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const page = readFileSync(new URL("src/home.js", import.meta.url), "utf8");
const help_of = new Function(`${page.match(/^const help_of = .*$/m)[0]}\nreturn help_of;`)();

test("of the row that was touched last, with its name", () => {
  const rows = [{ id: 7, label: "Bandwidth", help: "Lower latency, less range" }, { id: 8, label: "Volume" }];
  assert.deepEqual(help_of(rows, "7"), ["Bandwidth", "Lower latency, less range"]);
  for (const id of ["8", "9", ""]) assert.deepEqual(help_of(rows, id), [], "nothing to say");
});

test("in one place only, and read aloud", () => {
  assert.equal(page.match(/row\??\.help\b/g).length, 2, "help_of alone reads it");
  assert.match(page, /foot\.setAttribute\("aria-live", "polite"\)/);
});
