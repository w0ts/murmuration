// The web page's copy of the filter is the newest one, and does the same: node --test os/plugins/airdrop/private-js.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const source = readFileSync(new URL("src/private.js", import.meta.url), "utf8");
const { withoutPrivateLines } = await import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`);
const cases = readFileSync(new URL("../../../forks/tinkerglass/host/core/test/private-cases.txt", import.meta.url), "utf8")
  .split("\n").map((l) => l.split("\t").map((f) => f.replaceAll("\\t", "\t")));

test("it is made from the filter as it is now", () => {
  execFileSync(process.execPath, [fileURLToPath(new URL("private-js.mjs", import.meta.url)), "--check"], { stdio: "pipe" });
});

test("the shared cases", () => {
  let seen = 0;
  for (const [kind, line, left] of cases) {
    const want = { drop: "", keep: line, hide: left }[kind];
    if (want === undefined) continue;
    assert.equal(withoutPrivateLines(line).text, want, line);
    seen++;
  }
  assert.ok(seen > 60);
});

test("a log is saved only through it", () => {
  const page = readFileSync(new URL("src/home.js", import.meta.url), "utf8");
  assert.equal(page.match(/new Blob\(/g).length, 1);
  const save = page.slice(page.indexOf("async function save()"), page.indexOf("new Blob("));
  assert.match(save, /await import\("\/private\.js"\)[^]*withoutPrivateLines\(all\)/);
});
