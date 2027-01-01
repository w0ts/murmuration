// A lease that is taken while DJI's camera view is open (refused.h). Run: pnpm test
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { hostC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = hostC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("refused-");
const BIN = join(TMP, "refused");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-o", BIN, resolve(HERE, "refused_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

test("said once, asked seldom while the view is open, and at once when it has closed", () => {
  const p = spawnSync(BIN, { encoding: "utf8" });
  assert.equal(p.status, 0, p.stdout + p.stderr);
  assert.match(p.stdout, /^ok \d+$/m);
});
