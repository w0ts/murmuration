// The answers of the boot loader's console (view/console.h): whole, and without waiting for silence where that is certain.
// Run: pnpm test (or tsx --test mods/analog/test/console.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";
import { linuxC } from "../../../host/testing.ts";

const { after, before, test } = linuxC;

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const TMP = tmpDir("tg-console-");
const BIN = join(TMP, "console_test");

before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-std=gnu11", "-o", BIN, join(DIR, "console_test.c"), "-lpthread"], { stdio: "inherit" });
});
after(() => rmSync(TMP, { recursive: true, force: true }));

test("an answer is whole before it counts, quick or not", () => {
  const r = spawnSync(BIN, [], { encoding: "utf8", timeout: 60_000 });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
