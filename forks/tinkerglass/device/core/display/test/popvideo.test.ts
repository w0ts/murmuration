// A popup's frames in video memory (device/sdk/tg_popvideo.h): the app hands them to core.display, and is back at a file in RAM
// whenever that does not work, without a frame lost.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, "../../../..");
const skip = process.platform !== "linux" && "it needs a file without a name";

test("a popup's frames in video memory, and a file where that does not work", { skip }, (t) => {
  const TMP = tmpDir("popvideo-");
  t.after(() => rmSync(TMP, { recursive: true, force: true }));
  const source = readFileSync(join(HERE, "../display.c"), "utf8");
  const begin = source.indexOf("static tg_popup_hdr *popup_video(");
  const end = source.indexOf("\n}\n", source.indexOf("static popmap *popup_map(", begin));
  assert.ok(begin > 0 && end > begin, "popup_video and popup_map are where they were");
  writeFileSync(join(TMP, "popup_map.h"), source.slice(begin, end + 3));
  const bin = join(TMP, "driver");
  execFileSync("cc", ["-DTG_HOST", "-O1", "-g", "-Wall", "-Wextra", "-Werror", "-Wno-unused-parameter", "-Wno-format-truncation", "-std=gnu11",
    "-fsanitize=address,undefined", "-fno-sanitize-recover=all", `-DPOPUP_MAP="${join(TMP, "popup_map.h")}"`,
    "-I", join(REPO, "device/sdk"), "-I", join(REPO, "device/runtime/common"), "-I", join(REPO, "device/lib/ui"),
    "-o", bin, join(HERE, "popvideo_driver.c"), join(REPO, "device/lib/ui/ui.c"), join(REPO, "device/lib/ui/draw.c"),
    join(REPO, "device/runtime/common/tgc.c"), "-lm", "-lpthread"], { stdio: "inherit" });
  const run = (what: string, bytes: string) => {
    const root = join(TMP, `${what}-${bytes}`.replaceAll(" ", "-"));
    mkdirSync(join(root, "data/tinkerglass/run/display"), { recursive: true });
    mkdirSync(join(root, "data/tinkerglass/log"), { recursive: true });
    mkdirSync(join(root, "tmp"));
    const p = spawnSync(bin, [what], {
      env: { ...process.env, TG_ROOT: root, TG_UI_VIDEO: bytes, TG_UI_FONTS: join(REPO, "device/lib/ui/font"), TG_UI_KEYS: Array(400).fill("TIMEOUT").join(",") },
      encoding: "utf8",
    });
    assert.equal(p.status, 0, `${what}: ${p.signal} ${p.stdout}${p.stderr}`);
    return p.stdout.trim();
  };
  const file = "a file, which takes 8104 kB";
  assert.equal(run("video", "9000000"), "in video memory, the file takes 8 kB\nback");
  assert.equal(run("unseen", "9000000"), `not shown: ${file}`);
  assert.equal(run("unseen-waiting", "9000000"), `not shown: ${file}`);
  assert.equal(run("too little", "8000000"), `too little: ${file}`);
  assert.equal(run("nobody", "9000000"), `nobody there: ${file}`);
  assert.equal(run("slow", "9000000"), "in video memory");
  assert.equal(run("no-room", "9000000"), "ended");
  assert.equal(run("odd", ""), "refused");
});
