// A warning is answered with the word that came with it: node --test os/plugins/airdrop/word.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const page = readFileSync(new URL("src/home.js", import.meta.url), "utf8");
const line = (start) => page.split("\n").find((l) => l.trimStart().startsWith(start)) ?? assert.fail(`no ${start}`);
const sent = new Function("what", "place", "row", "text", "word", `const here = () => place;\n${line("const words = ")}\n${line("const more = text")}\nreturn [...words, ...more];`);

test("the word goes with a press, and only when there is one", () => {
  const row = { id: 2, label: "Set Europe", value: "" };
  assert.deepEqual(sent("ok", ["45", "0"], row, undefined, "a1"), ["ok", "45", "0", 2, "Set Europe", "", "a1"]);
  assert.deepEqual(sent("ok", ["45", "0"], row, undefined, ""), ["ok", "45", "0", 2, "Set Europe", ""]);
  assert.deepEqual(sent("type", ["45", "0"], row, "", "a1"), ["type", "45", "0", 2, "Set Europe", "", ""]);
});

test("a new word each second draws nothing anew", () => {
  const take = new Function("home", `let word = "old";\n${line("const { word: fresh")}\n${line("word = fresh")}\nreturn [word, rest];`);
  assert.deepEqual(take({ here: "45/0", word: "a1" }), ["a1", { here: "45/0" }]);
  assert.deepEqual(take({ here: "4/0" }), ["", { here: "4/0" }]);
  assert.match(page, /JSON\.stringify\(\[why, rest\]\)/);
});
