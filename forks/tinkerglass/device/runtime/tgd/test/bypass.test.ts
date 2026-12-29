// BACK at power-on (bypass.h): not used, used, or still used some seconds later. Run: pnpm test
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { linuxC } from "../../../../host/testing.ts";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = linuxC;
const HERE = dirname(fileURLToPath(import.meta.url)), COMMON = resolve(HERE, "../../common");
const TMP = tmpDir("bypass-"), BIN = join(TMP, "bypass");
before(() => {
  execFileSync("cc", ["-DTG_HOST", "-O1", "-Wall", "-Wextra", "-Werror", "-Wno-unused-parameter", "-Wno-format-truncation", "-std=gnu11",
    "-I", COMMON, "-I", resolve(HERE, "../../../sdk"), "-o", BIN, join(HERE, "bypass_driver.c"), join(COMMON, "tgc.c")], { stdio: "inherit" });
});
after(() => rmSync(TMP, { recursive: true, force: true }));

let n = 0;
/** Events as [ms, value]; 300 ms to use the key, and still used 2000 ms after that? */
function watch(events: [number, number][], still = 2000) {
  const dir = join(TMP, `in${n++}`);
  mkdirSync(dir);
  execFileSync("mkfifo", [join(dir, "event0")]);
  const [answer, ms] = execFileSync(BIN, [dir, "300", String(still)], { input: events.map((e) => e.join(" ")).join("\n") + "\n" }).toString().split(" ").map(Number);
  return { answer, ms };
}
const taps = (until: number) => Array.from({ length: Math.floor(until / 400) }, (_, i) => [[100 + i * 400, 1], [180 + i * 400, 0]] as [number, number][]).flat();

test("not used", () => assert.equal(watch([]).answer, 0));
test("one tap, or the end of a long press from before", () => {
  assert.equal(watch([[100, 1], [200, 0]]).answer, 1);
  assert.equal(watch([[100, 0]]).answer, 1);
});
test("tapped for a while, but not to the end", () => assert.equal(watch(taps(1000)).answer, 1));
test("tapped to the end", () => assert.equal(watch(taps(2300)).answer, 2));
test("held to the end", () => assert.equal(watch([[100, 1]]).answer, 2));
test("held, then let go", () => assert.equal(watch([[100, 1], [700, 0]]).answer, 1));
test("without a second question the first use ends it", () => {
  const { answer, ms } = watch([[100, 1]], 0);
  assert.equal(answer, 1);
  assert.ok(ms < 280, `${ms} ms`);
});
