// The recordings' page asks again while more is to come, and once only, whatever was changed: node --test os/plugins/airdrop/recordings.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const page = readFileSync(new URL("src/home.js", import.meta.url), "utf8");
const cut = (from) => page.slice(page.indexOf(from), page.indexOf("\n}\n", page.indexOf(from)) + 3);
const changes = cut("async function change("), reads = page.match(/^(let asks_at.*\n+)?async function recordings\(/m);
const source = `${changes}\n${reads[1] ?? ""}${cut("async function recordings(")}\nreturn { change, recordings };`;

/** The page with a clock of ours. `home`: what the goggles answer */
function world(home, web = { why: "" }) {
  const timers = new Map(), said = [], asked = [], drawn = [], locks = [];
  let last = 0;
  const given = {
    document: { hidden: false },
    ask: async (words) => { asked.push(words[0]); return { ...web, home: { ...home, said: words[0] === "clips" ? "" : home.said } }; },
    tell: (text) => said.push(text), trouble: (e) => { throw e; }, type: async () => "", show: () => assert.fail("that is the page of Settings"),
    make: () => ({}), put: (into) => into, folder: () => ({}), line: (row, locked) => { locks.push(locked); return row; }, clip: () => ({}), called: () => "",
    player: { list() {}, no: () => "" }, main: { replaceChildren: (...all) => drawn.push(all) },
    setTimeout: (what) => { timers.set(++last, what); return last; }, clearTimeout: (id) => timers.delete(id),
  };
  const it = new Function(...Object.keys(given), `let busy = false, shown = "", place = null, word = ""; const SOON = 1, here = () => place, clips = true;\n${source}`)(...Object.values(given));
  /** All that is due now, as the browser would */
  const due = async () => { const all = [...timers.values()]; timers.clear(); for (const what of all) await what(); return all.length; };
  return { ...it, given, due, timers, said, asked, drawn, locks };
}
const row = { id: -1, label: "Auto-record", value: "Off" };
const home = { days: [], at: "Recordings/0", rows: [row], note: "0 recordings", more: true };

test("one question at a time while more is to come", async () => {
  const w = world(home);
  await w.recordings();
  for (let i = 0; i < 3; i++) await w.change("next", row);
  assert.equal(w.timers.size, 1);
  assert.equal(await w.due(), 1);
  assert.equal(w.timers.size, 1, "and it goes on");
});

test("nothing more: it stops", async () => {
  const w = world({ ...home, more: false });
  await w.recordings();
  await w.change("next", row);
  assert.equal(w.timers.size, 0);
});

test("two answers at once, too", async () => {
  const w = world(home);
  await w.recordings();
  await Promise.all([w.recordings(), w.recordings(), w.change("next", row)]);
  assert.equal(w.timers.size, 1);
});

test("a change is drawn at once, and what was said is told last", async () => {
  const w = world({ ...home, said: "Not while armed" });
  await w.recordings();
  await w.change("next", row);
  assert.deepEqual([w.asked, w.drawn.length, w.said.at(-1)], [["clips", "next", "clips"], 2, "Not while armed"]);
});

test("with a drone the setting above them is locked for a guest only", async () => {
  for (const [beside, free, locked] of [[false, false, true], [true, false, true], [true, true, false]]) {
    const w = world({ ...home, beside: free }, { why: "Drone armed", beside });
    await w.recordings();
    assert.deepEqual(w.locks, [locked]);
    assert.equal(w.said[0], "Downloads: Drone armed");
  }
});

test("the whole page is one that a browser can begin", () => {
  assert.doesNotThrow(() => new Function(`return async () => {\n${page}\n};`));
});
