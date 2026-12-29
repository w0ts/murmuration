// Icon files (device/sdk/tg_icon.h, written by host/core/src/icon.ts): in runs they show the same picture, and no damage gets past it.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { packIcon } from "../../../host/core/src/icon.ts";
import { tmpDir } from "../../../host/leftovers.ts";

const HERE = dirname(fileURLToPath(import.meta.url)), ROOT = resolve(HERE, "../../..");
const TMP = tmpDir("tg-icon-"), BIN = join(TMP, "driver"), FILE = join(TMP, "icon.rgba");

before(() => {
  execFileSync("cc", ["-O1", "-g", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-D_GNU_SOURCE", "-fsanitize=address,undefined", "-fno-sanitize-recover=all",
    "-I", resolve(HERE, ".."), "-o", BIN, join(HERE, "icon_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const drive = (...args: (string | number)[]) => execFileSync(BIN, args.map(String), { encoding: "utf8", maxBuffer: 1 << 24 }).trim();
const show = (data: Uint8Array, step = 1000, maxw = 256, maxh = 256) => { writeFileSync(FILE, data); return drive("show", FILE, maxw, maxh, step); };

function icon(w: number, h: number, pixel: (i: number) => number): Uint8Array {
  const out = new Uint8Array(12 + w * h * 4), view = new DataView(out.buffer);
  out.set(new TextEncoder().encode("NC01"));
  view.setUint32(4, w, true);
  view.setUint32(8, h, true);
  for (let i = 0; i < w * h; i++) view.setUint32(12 + i * 4, pixel(i) >>> 0);
  return out;
}

const same = (raw: Uint8Array) => {
  const [w, h] = [4, 8].map((at) => new DataView(raw.buffer, raw.byteOffset).getUint32(at, true)), all = `${w} ${h} ${Buffer.from(raw.subarray(12)).toString("hex")}`;
  for (const step of [1, w, 1000]) assert.equal(show(packIcon(raw), step), all, `${step} pixels at a time`);
  assert.equal(show(raw, w), all);
};

test("every icon of ours is smaller in runs, and shows the same", () => {
  const dirs = ["device/core/settings", "mods/analog", "mods/pcdisplay", "mods/screencast", "../analog", "../open_ofdm"].map((d) => join(ROOT, d, "assets")).filter((d) => existsSync(d));
  const files = dirs.flatMap((d) => readdirSync(d).filter((f) => f.endsWith(".rgba")).map((f) => join(d, f)));
  assert.ok(files.length >= 4, files.join());
  for (const file of files) {
    const raw = new Uint8Array(readFileSync(file));
    assert.ok(packIcon(raw).length < raw.length / 2, file);
    same(raw);
  }
});

test("runs of every length, alone and between single pixels", () => {
  for (const n of [1, 2, 3, 127, 128, 129, 255, 256]) {
    same(icon(n, 1, () => 0x11223344));
    same(icon(256, 3, (i) => (i % (n + 3) < n ? 7 : i)));
  }
  same(icon(256, 2, (i) => i % 3 ? 0 : i));
});

test("what does not get smaller, and what is no icon, stays as it is", () => {
  const each = icon(20, 20, (i) => i * 0x01010101), cut = icon(20, 20, () => 0).subarray(0, 100), text = new TextEncoder().encode("no icon, only text");
  for (const raw of [each, cut, text, new Uint8Array(0)]) assert.equal(packIcon(raw), raw);
});

test("too large, empty, unknown and missing icons are refused", () => {
  const good = icon(200, 120, () => 5);
  assert.match(show(good, 1000, 200, 120), /^200 120 /);
  assert.equal(show(good, 1000, 199, 120), "no");
  assert.equal(show(packIcon(good), 1000, 200, 119), "no");
  for (const size of [0, 257, 0x10001, 0x80000001, 0xffffffff]) for (const at of [4, 8]) {
    const bad = packIcon(good).slice();
    new DataView(bad.buffer).setUint32(at, size, true);
    assert.equal(show(bad), "no", `${size} at ${at}`);
  }
  assert.equal(show(Uint8Array.from(good, (b, i) => (i === 3 ? 0x33 : b))), "no");
  assert.equal(drive("show", join(TMP, "none"), 256, 256, 9), "no");
});

test("a cut file is refused at every length, and no change writes past the picture", () => {
  for (const raw of [icon(40, 30, (i) => (i % 50 < 20 ? i : 9)), packIcon(icon(40, 30, (i) => (i % 50 < 20 ? i : 9)))]) {
    writeFileSync(FILE, raw);
    assert.match(drive("damage", FILE, 6000), /^cut 0 changed \d+$/);
  }
});
