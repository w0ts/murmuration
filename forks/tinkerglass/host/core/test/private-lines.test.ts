// The filter of both reports, with the cases that the web page and Home are tested with, too.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { Known, PrivateLines, withoutPrivateLines } from "../src/private-lines.ts";

const CASES = readFileSync(new URL("private-cases.txt", import.meta.url), "utf8")
  .split("\n").filter((l) => l && !l.startsWith("#")).map((l) => l.split("\t").map((f) => f.replaceAll("\\t", "\t")));
const of = (kind: string) => {
  const all = CASES.filter(([k]) => k === kind).map((c) => c.slice(1));
  assert.ok(all.length > 0, kind);
  return all;
};

test("each private form is found by itself", () => {
  for (const [line] of of("drop")) assert.deepEqual(withoutPrivateLines(`a\n${line}\nb\n`), { text: "a\nb\n", dropped: 1 }, line);
  for (const [line, without] of of("hide")) assert.deepEqual(withoutPrivateLines(line), { text: without, dropped: 0 }, line);
});

test("what looks like something private and is not stays", () => {
  for (const [line] of of("keep")) assert.deepEqual(withoutPrivateLines(`${line}\n`), { text: `${line}\n`, dropped: 0 }, line);
});

test("known names are found whatever is around them, and no part of another word", () => {
  const known = new Known(of("name").map(([name]) => name));
  for (const [line, without] of of("named")) assert.equal(known.hide(line), without);
});

test("a value in the next part of a long line is found", () => {
  const long = `${"a ".repeat(33_000)}sn: 1581FMADEUP00X7K2 ${"b ".repeat(40_000)}latitude: 12.345678 ${"c ".repeat(10)}`;
  const bytes = new TextEncoder().encode(`${long}\nafter\n`);
  for (const size of [1000, 65_536, 65_999, 66_003, 66_010, 200_000]) {
    const lines = new PrivateLines();
    let text = "";
    for (let at = 0; at < bytes.length; at += size) text += new TextDecoder().decode(lines.push(bytes.subarray(at, at + size)));
    text += new TextDecoder().decode(lines.end());
    assert.doesNotMatch(text, /1581F|12\.345/, `${size}`);
    assert.match(text, /after\n$/, `${size}`);
  }
});
