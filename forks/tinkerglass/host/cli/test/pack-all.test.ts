// `tg dev pack-all`: what os/package/parts.json, NAME and VERSION may say.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileName, readParts } from "../src/pack-all.ts";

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

test("a part that is missing or there twice, and an impossible name or version, end the build", () => {
  const list = (...dirs: string[]) => ({ "os/package/parts.json": JSON.stringify({ services: { dir: "os/package" }, parts: dirs.map((dir) => ({ dir })) }) });
  const cases: [Record<string, string>, RegExp][] = [[list("b"), /b has no mod\.json/], [list("a", "a"), /a is there twice/], [list("os/package"), /screencast is there twice/],
    [{ "os/package/VERSION": "new" }, /VERSION.*not possible/], [{ "os/package/VERSION": "0.6.0\n0.7.0" }, /not possible/], [{ "os/package/NAME": "a/b" }, /NAME.*not possible/]];
  for (const [over, why] of cases) reading(over, (home) => assert.throws(() => readParts(home), why));
});
