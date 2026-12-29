// The recordings' videos for the page's own player, from web/c/scene.c: clips.json, made anew only when what makes them is another.
// Then it needs ffmpeg with x264; else nothing. SPDX-License-Identifier: AGPL-3.0-or-later
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url)), to = `${here}clips.json`, room = `${here}../out/clips`;
const W = 640, H = 360, RATE = 24, KEY = 2 * RATE, QUALITY = 34;
const looks = Number(readFileSync(`${here}c/scene.h`, "utf8").match(/SCENE_LOOKS = (\d+)/)[1]);
const sum = createHash("sha256").update(["c/scene.h", "c/scene.c", "c/clip.c", "clips.mjs"].map((n) => readFileSync(here + n, "utf8")).join("\0")).digest("hex");
if (existsSync(to) && JSON.parse(readFileSync(to, "utf8")).of === sum) process.exit(0);

/** The units between the start codes (ISO 14496-10, annex B) */
function units(all) {
  const found = [];
  for (let at = all.indexOf("\0\0\x01", 0, "latin1"); at >= 0;) {
    const next = all.indexOf("\0\0\x01", at + 3, "latin1");
    let end = next < 0 ? all.length : next;
    while (all[end - 1] === 0) end--;
    found.push(all.subarray(at + 3, end));
    at = next;
  }
  return found;
}

function film(look) {
  const raw = `${room}/${look}.raw`, coded = `${room}/${look}.h264`;
  execFileSync("/bin/sh", ["-c", `"$0" ${look} ${W} ${H} ${RATE} > "$1"`, `${room}/clip`, raw]);
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgr0", "-s", `${W}x${H}`, "-r", RATE, "-i", raw, "-c:v", "libx264", "-threads", process.env.JOBS ?? 3,
    "-preset", "veryslow", "-profile:v", "high", "-bf", 0, "-g", KEY, "-keyint_min", KEY, "-sc_threshold", 0, "-crf", QUALITY, "-pix_fmt", "yuv420p", "-f", "h264", coded].map(String));
  const all = units(readFileSync(coded)), of = (kind) => all.find((u) => (u[0] & 31) === kind);
  // one unit for each picture; the encoder's own words about itself are left out
  const pictures = all.filter((u) => [1, 5].includes(u[0] & 31)).map((u) => { const long = Buffer.alloc(4); long.writeUInt32BE(u.length); return Buffer.concat([long, u]); });
  const keys = all.filter((u) => [1, 5].includes(u[0] & 31)).flatMap((u, i) => ((u[0] & 31) === 5 ? [i] : []));
  if (pictures.length % KEY || keys.some((k, i) => k !== i * KEY)) throw new Error(`clip ${look}: ${pictures.length} pictures, the whole ones at ${keys}`);
  return { sps: of(7).toString("base64"), pps: of(8).toString("base64"), sizes: pictures.map((p) => p.length), data: Buffer.concat(pictures).toString("base64") };
}

mkdirSync(room, { recursive: true });
execFileSync("cc", ["-O3", "-Wall", "-Wextra", "-Werror", "-o", `${room}/clip`, `${here}c/clip.c`, `${here}c/scene.c`, "-lm"]);
const films = Array.from({ length: looks }, (_, look) => film(look));
writeFileSync(to, JSON.stringify({ of: sum, w: W, h: H, rate: RATE, key: KEY, films }));
rmSync(room, { recursive: true });
process.stdout.write(`clips.json: ${films.map((f) => f.data.length).join(", ")} characters\n`);
