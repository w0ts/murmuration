// The radio's firmware goes to it whole and in the right order (view/load.c), quick or the way of before, on both goggles.
// Run: pnpm test (or tsx --test mods/analog/test/load.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";
import { linuxC } from "../../../host/testing.ts";
import { contractOf } from "./host-contract.ts";

const { after, before, test } = linuxC;

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const TMP = tmpDir("tg-load-");
const GOGGLES = ["zv902", "zv300"] as const;

before(() => {
  mkdirSync(join(TMP, "sys"));
  writeFileSync(join(TMP, "sys/system_properties.h"),
    "#define PROP_VALUE_MAX 92\nint __system_property_set(const char *, const char *);\nint __system_property_get(const char *, char *);\n");
  for (const goggles of GOGGLES) {
    execFileSync("cc", [
      "-O1", "-Wall", "-Wextra", "-std=gnu11", "-D_GNU_SOURCE", "-include", contractOf(TMP, goggles),
      "-I", TMP, "-I", join(DIR, "../../../device/sdk"),
      "-o", join(TMP, `load_${goggles}`), join(DIR, "load_test.c"), "-lpthread", "-lutil",
    ], { stdio: "inherit" });
  }
});
after(() => rmSync(TMP, { recursive: true, force: true }));

for (const goggles of GOGGLES) {
  test(`a load, ${goggles}`, () => {
    const cwd = join(TMP, `run-${goggles}`);
    mkdirSync(cwd);
    const r = spawnSync(join(TMP, `load_${goggles}`), [], { cwd, encoding: "utf8", timeout: 60_000 });
    assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
  });
}
