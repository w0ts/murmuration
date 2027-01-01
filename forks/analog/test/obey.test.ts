// Analog with the home screen (radio_obey.h): start, change, scan, stop, kills and failures, and what run/radio/status
// says meanwhile. The entry worker's rounds against the real service in a process of its own, with a pretended radio.
// Run: pnpm test (or tsx --test mods/analog/test/obey.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";
import { linuxC } from "../../../host/testing.ts";
import { g3Contract } from "./host-contract.ts";

const { after, before, test } = linuxC;

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const BIN = tmpDir("tg-obey-");

before(() => {
  const cc = (name: string, ...more: string[]) => execFileSync("cc", [
    "-include", g3Contract(BIN),
    "-O1", "-Wall", "-Wextra", "-Wno-unused-parameter", "-std=gnu11", "-D_GNU_SOURCE",
    "-I", join(DIR, "../../../device/sdk"), "-I", join(DIR, "../gen"),
    "-o", join(BIN, name), join(DIR, `${name}.c`), ...more, "-lpthread", "-lm",
  ], { stdio: "inherit" });
  cc("obey_test");
  cc("obey_service", join(DIR, "../view/logstamp.c"));      // the real one: killed services too
});
after(() => rmSync(BIN, { recursive: true, force: true }));

test("the home screen's word is obeyed, and it is told what is on", () => {
  const r = spawnSync(join(BIN, "obey_test"), [join(BIN, "obey_service")], { encoding: "utf8", timeout: 240_000 });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
