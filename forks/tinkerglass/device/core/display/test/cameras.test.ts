// When DJI's camera view is opened and closed for a page over it (cameras.h). Run: pnpm test
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { hostC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = hostC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("cameras-");
const BIN = join(TMP, "cameras");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-o", BIN, resolve(HERE, "cameras_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

test("opened once for the page, closed only when it was opened for it, left to a receiver that starts", () => {
  const p = spawnSync(BIN, { encoding: "utf8" });
  assert.equal(p.status, 0, p.stdout + p.stderr);
  assert.match(p.stdout, /^ok \d+$/m);
});
