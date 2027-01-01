// SPDX-License-Identifier: AGPL-3.0-or-later
// The way out of Analog: the recording is closed first, then the picture goes, and DJI's firmware comes back behind it.
// Run: pnpm test (or tsx --test mods/analog/test/leave.test.ts)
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
const BIN = tmpDir("tg-leave-");

before(() => {
  const cc = (...more: string[]) => execFileSync("cc", [
    "-include", g3Contract(BIN),
    "-O1", "-Wall", "-Wextra", "-Wno-unused-parameter", "-std=gnu11", "-D_GNU_SOURCE",
    "-I", join(DIR, "../../../device/sdk"), "-I", join(DIR, "../gen"), "-I", join(DIR, ".."), ...more,
  ], { stdio: "inherit" });
  const src = join(DIR, "leave_test.c");
  cc("-shared", "-fPIC", "-DDJIS_RECORDER", "-o", join(BIN, "libdjis.so"), src);
  cc("-rdynamic", '-DRADIO_ROOT="root"', '-DRADIO_HOME_DIR="root/home"', "-o", join(BIN, "leave_test"), src, join(DIR, "../record.c"), join(DIR, "../movtime.c"),
    "-L", BIN, "-ldjis", `-Wl,-rpath,${BIN}`, "-ldl", "-lpthread", "-lm");
});
after(() => rmSync(BIN, { recursive: true, force: true }));

test("the recording is closed first, and the picture does not wait for DJI's firmware", () => {
  const r = spawnSync(join(BIN, "leave_test"), [BIN], { encoding: "utf8", timeout: 120_000 });
  if (process.env.LEAVE_SAYS) process.stdout.write(r.stdout ?? "");
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
