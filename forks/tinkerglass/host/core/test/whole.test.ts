// The one package: what is refused, a try without some files, one part exchanged, and what the preview of an update says.
import assert from "node:assert/strict";
import { test } from "node:test";
import { readBundle, sha256Hex, type Bundle, type BundleMeta, type FileEntry } from "../src/bundle.ts";
import { device } from "../src/contract.ts";
import { composeLocalMods, readLocalModRelease } from "../src/mod/compose.ts";
import { validateManifest } from "../src/mod/manifest.ts";
import { writeModRelease } from "../src/mod/release.ts";
import { packIcons } from "../src/icon.ts";
import { exchangedVersion, exchangePart, hasCutFixes, partsOf, readWhole, wholeForTry, writeWhole, type Whole } from "../src/whole.ts";
import { writeBundle } from "../src/bundle.ts";

const txt = (s: string) => new TextEncoder().encode(s);
const entry = async (path: string, data: Uint8Array, label: FileEntry["label"], mode: FileEntry["mode"] = "0644"): Promise<FileEntry> =>
  ({ path, sha256: await sha256Hex(data), size: data.length, mode, label });

async function part(id: string, version: string, assets: Record<string, string | Uint8Array>) {
  const bin = `mods/${id}/bin/${id}`, files = new Map([[bin, txt(`${id}'s program`)], ...Object.entries(assets).map(([name, text]): [string, Uint8Array] => [`mods/${id}/assets/${name}`, typeof text === "string" ? txt(text) : text])]);
  const manifest = validateManifest({ schema: 3, sdk: "^1.0.0", id, name: id.toUpperCase(), version, summary: "s", license: "AGPL-3.0-or-later",
    platforms: { [device.platform]: "*" }, build: { bins: { [id]: { src: ["x.c"] } } }, assets: ["assets/*"] });
  // written twice, as the build does: then it can be made again from what is installed
  const { mod } = await readLocalModRelease(writeModRelease({ schema: 1, sdk: device.sdk, manifest,
    files: await Promise.all([...files].map(([path, data]) => path === bin ? entry(path, data, "exec", "0755") : entry(path, data, "file"))) }, files));
  return readLocalModRelease(writeModRelease(mod.meta, mod.files, mod.panel, mod.images));
}

async function core(version: string, tgd: string): Promise<Bundle> {
  const files = new Map([[device.files.tgd, txt(tgd)], [device.files.usbd, txt("usbd")], [device.files.loader, txt("loader")], [device.files.boot_rc, txt("rc")]]);
  const meta: BundleMeta = { schema: 2, name: "tinkerglass", version, sdk: device.sdk, platform: device.platform, mods: [], runtime: { files: [
    await entry(device.files.tgd, files.get(device.files.tgd)!, "exec", "0755"), await entry(device.files.usbd, files.get(device.files.usbd)!, "exec", "0755"),
    await entry(device.files.loader, files.get(device.files.loader)!, "lib"), await entry(device.files.boot_rc, files.get(device.files.boot_rc)!, "file")] } };
  return { source: "local", meta, files };
}

async function whole(over: Partial<Whole["meta"]> = {}, tgd = "\x7fELF\0cannot sync /vendor (%s): %s\0"): Promise<Whole> {
  const version = over.version ?? "0.6.0-dev";
  const bundle = await composeLocalMods(await core(version, tgd), [await part("one", "1.0.0", { a: "a", big: "big" }), await part("two", "1.0.0", { b: "b" })]);
  return { bundle, texts: { "licences/one/LICENSE": txt("text") },
    meta: { schema: 1, name: "Goggles", version, try_without: ["mods/one/assets/big"], exchanged: [], ...over } };
}

test("the file comes back as it was, with its texts, and they are not for the goggles", async () => {
  const w = await whole(), back = await readWhole(writeWhole(w));
  assert.deepEqual(back.meta, w.meta);
  assert.deepEqual(Object.keys(back.texts), ["licences/one/LICENSE"]);
  assert.deepEqual([...back.bundle.files.keys()].sort(), [...w.bundle.files.keys()].sort());
  assert.ok(![...back.bundle.files.keys()].some((p) => p.includes("licences")));
});

test("anything else than the whole is refused: an update removes what is not in it", async () => {
  const w = await whole();
  await assert.rejects(readWhole(writeBundle(w.bundle.meta, w.bundle.files)), /single package/);
  assert.throws(() => writeWhole({ ...w, texts: {} }), /no licence texts/);
  assert.throws(() => writeWhole({ ...w, meta: { ...w.meta, version: "1.0.0" } }), /says 1\.0\.0/);
  assert.throws(() => writeWhole({ ...w, meta: { ...w.meta, try_without: ["mods/one/assets/none"] } }), /not there/);
  const bare = await core("0.6.0-dev", "tgd");
  assert.throws(() => writeWhole({ ...w, bundle: bare }), /only the core/);
});

test("a try from memory of a part whose icon was put into runs: its own list says so too", async () => {
  const icon = new Uint8Array(12 + 64 * 4);
  icon.set(new TextEncoder().encode("NC01"));
  icon[4] = icon[8] = 8;
  const w = await whole(), parts = [await part("one", "1.0.0", { "icon.rgba": icon, big: "big" }), await part("two", "1.0.0", { b: "b" })];
  const packed = { ...w, bundle: await packIcons(await composeLocalMods(await core(w.meta.version, "tgd"), parts)) };
  assert.ok(packed.bundle.files.get("mods/one/assets/icon.rgba")!.length < icon.length);
  const small = await wholeForTry(await readWhole(writeWhole(packed)));
  assert.ok(!small.files.has("mods/one/assets/big"));
  assert.deepEqual(small.files.get("mods/one/assets/icon.rgba"), packed.bundle.files.get("mods/one/assets/icon.rgba"));
});

test("the power cut fixes are looked for in the tgd itself", async () => {
  assert.equal(hasCutFixes((await whole()).bundle), true);
  assert.equal(hasCutFixes((await whole({}, "\x7fELF an older one")).bundle), false);
});

test("a try has the same files without the marked ones; only that part's own list is another", async () => {
  const w = await whole(), small = await wholeForTry(w);
  const gone = [...w.bundle.files.keys()].filter((p) => !small.files.has(p));
  assert.deepEqual(gone, ["mods/one/assets/big"]);
  const other = [...small.files].filter(([p, data]) => !Buffer.from(data).equals(Buffer.from(w.bundle.files.get(p)!))).map(([p]) => p);
  assert.deepEqual(other, [`mods/one/${device.files.mod_release}`]);
  assert.deepEqual(partsOf(small).map((m) => m.manifest.id), ["one", "two"]);
});

test("one part exchanged: its place stays, the others are untouched, the version says so", async () => {
  const w = await whole(), fresh = await composeLocalMods(await core("0.6.0-dev", "x"), [await part("one", "1.1.0", { a: "new", c: "c" })]);
  const next = await exchangePart(w, fresh, "one", ["mods/one/assets/c"]);
  assert.equal(next.bundle.meta.version, "0.6.0-dev.one");
  assert.deepEqual(next.meta.exchanged, ["one"]);
  assert.deepEqual(next.meta.try_without, ["mods/one/assets/c"]);
  assert.deepEqual(partsOf(next.bundle).map((m) => `${m.manifest.id} ${m.manifest.version}`), ["one 1.1.0", "two 1.0.0"]);
  for (const [path, data] of w.bundle.files) if (!path.startsWith("mods/one/")) assert.equal(next.bundle.files.get(path), data, path);
  assert.ok(!next.bundle.files.has("mods/one/assets/big"));
  await readWhole(writeWhole(next));
  await assert.rejects(exchangePart(w, fresh, "two", []), /not a part/);
});

test("the version of a file with exchanged parts is never that of a tested one", () => {
  const cases = [["0.6.0", "analog", "0.6.0-dev.analog"], ["0.6.0-dev", "analog", "0.6.0-dev.analog"], ["0.6.0-dev.analog", "analog", "0.6.0-dev.analog"],
    ["0.6.0-dev.analog", "open_ofdm", "0.6.0-dev.analog.open-ofdm"]];
  for (const [from, id, to] of cases) assert.equal(exchangedVersion(from, id), to);
  assert.throws(() => exchangedVersion(`0.6.0-dev.${"x".repeat(36)}`, "analog"), /too long/);
});

test("one wrong bit anywhere, or a missing end, is refused", async () => {
  const zip = writeWhole(await whole());
  await readWhole(zip);
  for (let at = 0; at < zip.length; at += 5) {
    const bad = zip.slice();
    bad[at] ^= 1 << (at % 8);
    await assert.rejects(readWhole(bad), undefined, `byte ${at}`);
  }
  for (let end = 0; end < zip.length; end += 101) await assert.rejects(readWhole(zip.slice(0, end)), undefined, `${end} bytes`);
  await assert.rejects(readWhole(zip.slice(0, -1)));
});

test("lists of another shape are refused with a sentence", async () => {
  const w = await whole();
  const damaged = [null, { ...w.bundle.meta, mods: 5 }, { ...w.bundle.meta, mods: [null] }, { ...w.bundle.meta, runtime: undefined },
    { ...w.bundle.meta, runtime: { files: [null] } }, { ...w.bundle.meta, runtime: { files: [{ ...w.bundle.meta.runtime.files[0], path: 5 }] } },
    { ...w.bundle.meta, runtime: { files: [{ ...w.bundle.meta.runtime.files[0], label: "x" }] } }];
  for (const meta of damaged)
    await assert.rejects(readBundle(writeBundle(meta as BundleMeta, w.bundle.files), "local"), (e: Error) => !(e instanceof TypeError) && /bundle|label/.test(e.message));
});
