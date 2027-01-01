// `tg dev pack-all`: what os/package/parts.json, NAME and VERSION may say.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";
import type { Bundle } from "../../core/src/bundle.ts";
import { fileName, readParts, triedWithout } from "../src/pack-all.ts";
import { openLock, txRule } from "../src/txlock.ts";

function project(over: Record<string, string> = {}): string {
  const home = mkdtempSync(join(tmpdir(), "parts-"));
  const files: Record<string, string> = {
    "os/package/NAME": "Goggles system\n", "os/package/VERSION": "0.6.0-dev\n", "os/package/mod.json": '{"id":"screencast"}', "a/mod.json": '{"id":"a"}',
    "os/package/parts.json": JSON.stringify({ services: { dir: "os/package", env: { SMALL: "1" } }, parts: [{ dir: "a", try_without: ["x"] }] }), ...over };
  for (const [path, text] of Object.entries(files)) { mkdirSync(join(home, path, ".."), { recursive: true }); writeFileSync(join(home, path), text); }
  return home;
}

function reading<T>(over: Record<string, string>, then: (home: string) => T): T {
  const home = project(over);
  try { return then(home); } finally { rmSync(home, { recursive: true, force: true }); }
}

test("name, version and parts come from one place each", () => reading({}, (home) => {
  const p = readParts(home);
  assert.deepEqual([p.name, p.version, p.services.id, p.services.env.SMALL], ["Goggles system", "0.6.0-dev", "screencast", "1"]);
  assert.deepEqual(p.parts, [{ dir: join(home, "a"), id: "a", tryWithout: ["x"] }]);
  assert.equal(fileName(p.name, p.version), "goggles-system-0.6.0-dev.zip");
}));

test("a part behind a switch is in it only with the switch", () => reading({ "b/mod.json": '{"id":"b"}',
  "os/package/parts.json": JSON.stringify({ services: { dir: "os/package" }, parts: [{ dir: "a" }, { dir: "b", only_with: "WITH_B" }] }) }, (home) => {
  const ids = (env: NodeJS.ProcessEnv) => readParts(home, env).parts.map((p) => p.id);
  assert.deepEqual([ids({}), ids({ WITH_B: "" }), ids({ WITH_B: "0" }), ids({ WITH_B: "1" })], [["a"], ["a"], ["a"], ["a", "b"]]);
}));

test("a part that can be left out is in it without a word, and not with a 0", () => reading({ "b/mod.json": '{"id":"b"}',
  "os/package/parts.json": JSON.stringify({ services: { dir: "os/package" }, parts: [{ dir: "a" }, { dir: "b", unless: "B" }] }) }, (home) => {
  const ids = (env: NodeJS.ProcessEnv) => readParts(home, env).parts.map((p) => p.id);
  assert.deepEqual([ids({}), ids({ B: "" }), ids({ B: "1" }), ids({ B: "0" })], [["a", "b"], ["a", "b"], ["a", "b"], ["a"]]);
}));

test("a service behind a switch is built only with the switch, whatever else is set", () => reading({
  "os/package/parts.json": JSON.stringify({ services: { dir: "os/package", env: { SMALL: "1" }, only_with: ["WITH_C"] }, parts: [] }) }, (home) => {
  const env = (from: NodeJS.ProcessEnv) => readParts(home, from).services.env;
  // empty, not missing: build.sh takes every other word as on, also a 0 of the environment
  for (const off of [{}, { WITH_C: "" }, { WITH_C: "0" }]) assert.deepEqual(env(off), { SMALL: "1", WITH_C: "" });
  assert.deepEqual(env({ WITH_C: "1" }), { SMALL: "1", WITH_C: "1" });
}));

test("Betaflight setup is left out of our package, and comes back with BETAFLIGHT=1", () => {
  const env = (from: NodeJS.ProcessEnv) => readParts(resolve(import.meta.dirname, "../../../../.."), from).services.env;
  assert.deepEqual([env({}).BETAFLIGHT, env({ BETAFLIGHT: "1" }).BETAFLIGHT, env({}).BACKPACK], ["", "1", "1"]);
});

test("a part that is missing or there twice, and an impossible name or version, end the build", () => {
  const list = (...dirs: string[]) => ({ "os/package/parts.json": JSON.stringify({ services: { dir: "os/package" }, parts: dirs.map((dir) => ({ dir })) }) });
  const cases: [Record<string, string>, RegExp][] = [[list("b"), /b has no mod\.json/], [list("a", "a"), /a is there twice/], [list("os/package"), /screencast is there twice/],
    [{ "os/package/VERSION": "new" }, /VERSION.*not possible/], [{ "os/package/VERSION": "0.6.0\n0.7.0" }, /not possible/], [{ "os/package/NAME": "a/b" }, /NAME.*not possible/]];
  for (const [over, why] of cases) reading(over, (home) => assert.throws(() => readParts(home), why));
});

test("the Mac app stays out of a load from memory, and may be missing", () => {
  const p = readParts(resolve(import.meta.dirname, "../../../../.."), {}).services, app = "mods/screencast/assets/Murmuration-Screen-Mirroring.zip";
  const having = (...paths: string[]) => ({ files: new Map(paths.map((path) => [path, new Uint8Array()])) }) as unknown as Bundle;
  assert.deepEqual(triedWithout(p, having(app, "mods/screencast/assets/net.json")), [app]);
  assert.deepEqual(triedWithout(p, having("mods/screencast/assets/net.json")), []);
  // any other name has to be there: whole.ts refuses a package that leaves out what it has not
  assert.deepEqual(triedWithout({ ...p, tryWithout: ["x"] }, having()), ["mods/screencast/assets/x"]);
});

test("a package with fpvOS leaves the build only with the transmitter locked in both programs", () => {
  const closed = "fpvos-tx-lock 1 closed", open = "fpvos-tx-lock 1 open", view = "mods/fpvos/bin/fpvos_view", core = "mods/fpvos/assets/fpvos_l1c_standalone.bin";
  const having = (files: Record<string, string>) => Object.entries(files).map(([path, text]) => [path, new TextEncoder().encode(`\u0000\u00ff${text}\u0000`)] as const);
  const said: string[] = [], rule = (files: Record<string, string>, BENCH_TX?: string) => txRule(having(files), (s) => said.push(s), { env: { BENCH_TX }, isBuild: true });
  assert.deepEqual([rule({ [view]: closed, [core]: closed }), rule({ "mods/analog/bin/analog_view": "x" }), rule({ "mods/analog/bin/analog_view": "x" }, "1")], [null, null, null]);
  const cases: [Record<string, string>, string[]][] = [[{ [view]: "old", [core]: closed }, [view]], [{ [view]: closed }, [core]], [{ "mods/fpvos/fpvos.so": "x" }, [view, core]],
    [{ [view]: closed + open, [core]: closed }, [view]], [{ [view]: closed, [core]: closed, "mods/fpvos/bin/new": open }, ["mods/fpvos/bin/new"]],
    [{ "mods/other/bin/fpvos_view": "old" }, ["mods/other/bin/fpvos_view"]]];
  for (const [files, names] of cases) {
    assert.deepEqual(openLock(having(files)), names);
    for (const word of [undefined, "", "0", "yes"]) assert.match(rule(files, word) ?? "", /could transmit/);
  }
  assert.deepEqual(said, []);
  assert.equal(rule({ [view]: open, [core]: open }, "1"), null);
  assert.match(said.join(), /CAN TRANSMIT/);
  assert.match(rule({ [view]: closed, [core]: closed }, "1") ?? "", /unset BENCH_TX/);
});
