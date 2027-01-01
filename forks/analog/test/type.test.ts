// SPDX-License-Identifier: AGPL-3.0-or-later
// DJI's UI is given the last aircraft type while Analog has the radio, or its menu stays dead.
// Run: pnpm test (or tsx --test mods/analog/test/type.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";
import { linuxC } from "../../../host/testing.ts";
import { g3Contract } from "./host-contract.ts";

const { after, before, test } = linuxC;

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const BIN = tmpDir("tg-type-");

before(() => {
  const cc = (...more: string[]) => execFileSync("cc", [
    "-include", g3Contract(BIN),
    "-O1", "-Wall", "-Wextra", "-Wno-unused-parameter", "-std=gnu11", "-D_GNU_SOURCE",
    "-I", join(DIR, "../../../device/sdk"), "-I", join(DIR, "../gen"), "-I", join(DIR, ".."), ...more,
  ], { stdio: "inherit" });
  const src = join(DIR, "type_test.c");
  // bound at load, as the goggles' linker does it
  mkdirSync(join(BIN, "other"));
  cc("-shared", "-fPIC", "-Wl,-z,now", "-DDJIS_LIBRARY", "-o", join(BIN, "libapp_util.so"), src);
  cc("-shared", "-fPIC", "-Wl,-z,now", "-DDJIS_LIBRARY", "-DOTHER", "-o", join(BIN, "other/libapp_util.so"), src);
  cc("-rdynamic", "-o", join(BIN, "type_test"), src, "-L", BIN, "-lapp_util", `-Wl,-rpath,${BIN},--enable-new-dtags`, "-ldl", "-lpthread", "-lm");
});
after(() => rmSync(BIN, { recursive: true, force: true }));

test("no aircraft type becomes the last one while Analog has the radio", () => {
  const r = spawnSync(join(BIN, "type_test"), [BIN], { encoding: "utf8", timeout: 20_000 });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
test("where DJI's function is not found nothing is taken over, and the UI gets every type", () => {
  const env = { ...process.env, LD_LIBRARY_PATH: join(BIN, "other") };
  const r = spawnSync(join(BIN, "type_test"), [BIN, "other"], { encoding: "utf8", timeout: 20_000, env });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
