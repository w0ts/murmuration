// display.c's lock_held removes the file of an owner that is gone. Seen on the goggles 2026-12-28: it removed the file of the next
// owner, which had just locked it. Home then waited 4.5 s for a page that nobody showed.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("lock-held-");
after(() => rmSync(TMP, { recursive: true, force: true }));

test("nobody gets the lock of a file that is being removed", () => {
  const source = readFileSync(resolve(HERE, "../display.c"), "utf8");
  const begin = source.indexOf("static int lock_held(const char *path, const char *what) {");
  const end = source.indexOf("\n}\n", begin);
  assert.ok(begin > 0 && end > begin, "lock_held is where it was");
  writeFileSync(join(TMP, "lock_held.h"), source.slice(begin, end + 3));
  const bin = join(TMP, "driver");
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", `-DLOCK_HELD="${join(TMP, "lock_held.h")}"`, "-o", bin, resolve(HERE, "lock_held_driver.c")]);
  assert.equal(execFileSync(bin, [join(TMP, "lock")]).toString(),
    "held 1, there 1\nonly looked at 0, there 1\nlet go 0, there 0, removed 1, somebody got its lock 0\n");
});
