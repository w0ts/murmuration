// display.c's popup_remove and popup_ram_reclaim: a page's file never gets shorter while somebody has it mapped (home_over ended with
// SIGBUS, 2026-12-30), and one that a crashed app left is gone all the same.
// Run: pnpm test (or tsx --test device/core/display/test/left_file.test.ts)
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("left-file-");
after(() => rmSync(TMP, { recursive: true, force: true }));

test("a page that closes takes nothing from who still reads it, and one that was left is gone", () => {
  const source = readFileSync(resolve(HERE, "../display.c"), "utf8");
  const cut = (from: string) => {
    const begin = source.indexOf(from), end = source.indexOf("\n}\n", begin);
    assert.ok(begin > 0 && end > begin, `${from} is where it was`);
    return source.slice(begin, end + 3);
  };
  writeFileSync(join(TMP, "parts.h"), ["static void popup_remove(void *arg) {", "static int popup_names(const char *path, int fd) {", "static void popup_ram_reclaim(void) {"].map(cut).join("\n"));
  const run = join(TMP, "run"), bin = join(TMP, "driver");
  mkdirSync(run);
  const include = ["sdk", "runtime/common"].flatMap((d) => ["-I", resolve(HERE, "../../..", d)]);
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-D_GNU_SOURCE", ...include, `-DPARTS="${join(TMP, "parts.h")}"`, `-DTMP="${run}"`, "-o", bin, resolve(HERE, "left_file_driver.c")]);
  assert.equal(execFileSync(bin, { encoding: "utf8" }), "closed 200 times: 0 readers lost\nleft: gone, still read 1, free 1\nnew: there 1, there 1, another 1\nwithout a lock: whole 1\n");
});
