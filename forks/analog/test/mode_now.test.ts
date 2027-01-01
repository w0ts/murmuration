// Whether Analog is on lasts for one power-on, and nothing on flash says it (mode_now.h): the entry's rounds without the home screen
// against the real service, a crash of the one, the other and both, off and on, and the file of an older Analog.
// Run: pnpm test (or tsx --test mods/analog/test/mode_now.test.ts)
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
const BIN = tmpDir("tg-mode-now-");

before(() => {
  const cc = (name: string, src: string, ...more: string[]) => execFileSync("cc", [
    "-include", g3Contract(BIN),
    "-O1", "-Wall", "-Wextra", "-Wno-unused-parameter", "-std=gnu11", "-D_GNU_SOURCE",
    "-I", join(DIR, "../../../device/sdk"), "-I", join(DIR, "../gen"),
    "-o", join(BIN, name), join(DIR, src), ...more, "-lpthread", "-lm",
  ], { stdio: "inherit" });
  cc("mode_now_test", "mode_now_test.c");
  cc("mode_service", "obey_service.c", join(DIR, "../view/logstamp.c"));      // the real one: killed services too
});
after(() => rmSync(BIN, { recursive: true, force: true }));

test("on lasts for one power-on, and an older Analog never reads it", () => {
  const r = spawnSync(join(BIN, "mode_now_test"), [join(BIN, "mode_service")], { encoding: "utf8", timeout: 120_000 });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
