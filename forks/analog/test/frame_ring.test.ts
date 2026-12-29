// The frames that wait for the decoder (view/frame_ring.h). Run: pnpm test (or tsx --test mods/analog/test/frame_ring.test.ts)
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../host/leftovers.ts";
import { hostC } from "../../../host/testing.ts";

const { after, before, test } = hostC;

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));
const BIN = tmpDir("tg-frame-ring-");

before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-std=gnu11", "-o", join(BIN, "frame_ring_test"), join(DIR, "frame_ring_test.c")], { stdio: "inherit" });
});
after(() => rmSync(BIN, { recursive: true, force: true }));

test("a short stop of the decoder costs nothing, a long one is seen, and the ring stays small", () => {
  const r = spawnSync(join(BIN, "frame_ring_test"), { encoding: "utf8" });
  assert.equal(r.status, 0, `the C test failed:\n${r.stdout ?? ""}${r.stderr ?? ""}`);
});
