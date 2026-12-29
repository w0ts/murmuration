// The softened picture behind a panel of the home screen: what may ask for it, where it lies, and that it gives way.
// Run: pnpm test (or tsx --test mods/analog/test/panel_blur.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync, rmSync, existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { linuxC } from "../../../host/testing.ts";
import { tmpDir } from "../../../host/leftovers.ts";

const { after, before, test } = linuxC;
const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const BIN = tmpDir("tg-panel-blur-");

before(() => {
  execFileSync("cc", ["-O2", "-Wall", "-Wextra", "-std=gnu11", "-D_GNU_SOURCE", "-o", join(BIN, "panel_blur_test"), join(DIR, "panel_blur_test.c"), "-lpthread", "-lm"], { stdio: "inherit" });
});
after(() => rmSync(BIN, { recursive: true, force: true }));

test("blur behind a panel", () => {
  const r = spawnSync(join(BIN, "panel_blur_test"), [], { encoding: "utf8", timeout: 20000 });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});

test("both receivers have the same file", { skip: !existsSync(join(DIR, "../../open_ofdm/view")) && "only this receiver is here" }, () => {
  assert.equal(readFileSync(join(DIR, "../view/panel_blur.h"), "utf8"), readFileSync(join(DIR, "../../open_ofdm/view/panel_blur.h"), "utf8"));
});
