// display.c's life_poll: a hung app's card stays off the screen, also when its picture file is emptied meanwhile. Else the card
// that nobody sees would have every button.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("hung-file-");
after(() => rmSync(TMP, { recursive: true, force: true }));

test("a hung card stays off when its file is emptied, and the next one is shown", () => {
  const source = readFileSync(resolve(HERE, "../display.c"), "utf8");
  const begin = source.indexOf("static int life_poll(int held) {");
  const end = source.indexOf("\n}\n", begin);
  assert.ok(begin > 0 && end > begin, "life_poll is where it was");
  writeFileSync(join(TMP, "life_poll.h"), source.slice(begin, end + 3));
  const bin = join(TMP, "driver");
  const sdk = resolve(HERE, "../../../sdk");
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-I", sdk, `-DLIFE_POLL="${join(TMP, "life_poll.h")}"`, "-o", bin, resolve(HERE, "hung_file_driver.c")]);
  mkdirSync(join(TMP, "run"));
  assert.equal(execFileSync(bin, [join(TMP, "run")]).toString(), "empty 0 1 let go 0 nobody there 0 1\nfresh 0\nhung 1\nemptied 1\nclosed 0\nnext 0\nolder 0\n" +
    "no flight 0 1 goes on 0\nbusy, only the second counts: 10 s\nin flight: 1.5 s\n");
});
