// `tg update` against fake goggles with the real server and tgd (Linux): the preview, what goes, both refusals, the way back.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, readlinkSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { killAll, tmpDir } from "../../leftovers.ts";
import { linuxC } from "../../testing.ts";
import { buildHostLink, buildHostTgd, fakeEnv, makeFakeRoot } from "../../../device/runtime/tgd/test/hostbuild.ts";
import { connectAdb } from "../src/adblink.ts";
import { sha256Hex, type Bundle, type BundleMeta, type FileEntry } from "../src/bundle.ts";
import { device, firmwareInfo } from "../src/contract.ts";
import { LinkGoggles } from "../src/goggles.ts";
import { install, setBootMode } from "../src/install.ts";
import { Role } from "../src/link.ts";
import { composeLocalMods, readLocalModRelease } from "../src/mod/compose.ts";
import { validateManifest } from "../src/mod/manifest.ts";
import { writeModRelease } from "../src/mod/release.ts";
import { connected } from "../src/selinux.ts";
import { watchTiming } from "../src/session.ts";
import { planUpdate, sameAsPlanned, updateText, type UpdatePlan } from "../src/update.ts";
import { partsOf, readWhole, writeWhole, type Whole } from "../src/whole.ts";
import { FakeGoggles } from "./fake.ts";

const { after, before, test } = linuxC;
const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const TMP = tmpDir("update-"), TGD = join(TMP, "tgd"), LINK = join(TMP, "tinkerglass_link");
const FIXED = "cannot sync /vendor (";      // what a tgd with the fixes for a power cut has in it (whole.ts)
const fakes: FakeGoggles[] = [];
const fw = firmwareInfo("01.00.1600");
const txt = (s: string) => new TextEncoder().encode(s);
watchTiming.pollMs = 100;

before(() => { buildHostTgd(REPO, TGD); buildHostLink(REPO, LINK); });
after(async () => {
  for (const f of fakes) spawnSync(TGD, ["stop"], { env: fakeEnv(f.root) });
  await killAll(fakes.flatMap((f) => f.servers));
});

const entry = async (path: string, data: Uint8Array, label: FileEntry["label"], mode: FileEntry["mode"] = "0644"): Promise<FileEntry> =>
  ({ path, sha256: await sha256Hex(data), size: data.length, mode, label });

async function part(id: string, version: string, big = "") {
  const program = `mods/${id}/${id}.so`, files = new Map([[program, txt(`${id} ${version}`)]]);
  if (big) files.set(`mods/${id}/assets/big`, txt(big));
  const manifest = validateManifest({ schema: 3, sdk: "^1.0.0", id, name: `The ${id}`, version, summary: "s", platforms: { zv902: "1.0.1600" },
    build: { preload: { src: ["x.c"] } }, ...(big ? { assets: ["assets/*"] } : {}) });
  const list = await Promise.all([...files].map(([path, data]) => entry(path, data, path === program ? "lib" : "file")));
  const { mod } = await readLocalModRelease(writeModRelease({ schema: 1, sdk: device.sdk, manifest, files: list }, files));
  return readLocalModRelease(writeModRelease(mod.meta, mod.files, mod.panel, mod.images));
}

/** Without the fixes: the same program with other words in that place. */
function tgd(fixed: boolean): Uint8Array {
  const own = new Uint8Array(readFileSync(TGD)), at = Buffer.from(own).indexOf(FIXED);
  assert.ok(at > 0, "tgd has the fixes");
  if (!fixed) own.set(Buffer.from(FIXED.replace("sync", "SYNC")), at);
  return own;
}

async function core(version: string, fixed: boolean): Promise<Bundle> {
  const data: [string, Uint8Array, FileEntry["label"], FileEntry["mode"]?][] = [
    ["bin/tgd", tgd(fixed), "exec", "0755"],
    [device.files.usbd, txt("usbd"), "exec", "0755"], ["lib/loader.so", txt("loader"), "lib"], ["boot.rc", txt("boot rc"), "file"]];
  const link = new Uint8Array(readFileSync(LINK)), display = txt(`display ${version}`);
  const meta: BundleMeta = { schema: 2, name: "tinkerglass", version, sdk: device.sdk, runtime: { files: await Promise.all(data.map((d) => entry(...d))) }, mods: [
    { manifest: validateManifest({ schema: 2, id: "core.display", name: "Display", version, summary: "s", build: { preload: { src: ["d.c"] } } }),
      files: [await entry("core/display.so", display, "lib")] },
    { manifest: validateManifest({ schema: 2, id: "core.link", name: "Link", version, summary: "s", build: { bins: { tinkerglass_link: { src: ["link.c"] } } } }),
      files: [await entry(device.files.link, link, "exec", "0755")] }] };
  return { source: "local", meta, files: new Map([...data.map(([p, d]): [string, Uint8Array] => [p, d]), ["core/display.so", display], [device.files.link, link]]) };
}

/** Through its file, as the command reads it. */
async function whole(version: string, parts: Awaited<ReturnType<typeof part>>[], over: { fixed?: boolean; without?: string[]; exchanged?: string[] } = {}): Promise<Whole> {
  return readWhole(writeWhole({ bundle: await composeLocalMods(await core(version, over.fixed ?? true), parts), texts: { "licences/x": txt("text") },
    meta: { schema: 1, name: "Goggles", version, try_without: over.without ?? [], exchanged: over.exchanged ?? [] } }));
}

async function goggles() {
  const root = mkdtempSync(join(TMP, "root-"));
  makeFakeRoot(root);
  const dev = new FakeGoggles(root);
  fakes.push(dev);
  await connected(dev);
  const link = async () => {
    const data = new Uint8Array(readFileSync(LINK));
    return new LinkGoggles(await connectAdb(dev, { data, sha256: await sha256Hex(data) }, Role.CLI, "update test"), "adb");
  };
  const f = { root, g: await link(), current: () => readlinkSync(join(root, "vendor/tinkerglass/current")),
    put: async (w: Whole, p: UpdatePlan) => {
      const r = await install(f.g, p.bundle, { mods: partsOf(p.bundle).map((m) => m.manifest.id), bootStart: p.bootStart }, {
        firmware: fw, target: p.temporary ? "ram" : "vendor", log: () => {}, reconnect: link, reconnected: (g) => { f.g = g; },
        preflight: () => sameAsPlanned(f.g, w, fw, p) });
      assert.equal(r.ok, true, r.error);
    } };
  return f;
}

test("the whole is installed, updated and gone back from in one step, and the preview names what goes", async () => {
  const f = await goggles();
  const one = await whole("0.6.0", [await part("analog", "1.0.0"), await part("lookup", "1.0.0"), await part("home", "1.0.0")]);
  const first = await planUpdate(f.g, one, fw, false);
  assert.deepEqual(first.changes.map((c) => c.action), ["add", "add", "add"]);
  assert.equal(first.back, null);
  assert.ok(!readdirSync(join(f.root, "vendor")).includes("tinkerglass"), "a preview writes nothing");
  await f.put(one, first);
  const was = f.current();
  await setBootMode(f.g, "on");

  const two = await whole("0.6.1", [await part("analog", "1.1.0"), await part("home", "1.0.0"), await part("fonts", "1.0.0")]);
  const p = await planUpdate(f.g, two, fw, false);
  assert.deepEqual(p.changes.map((c) => `${c.action} ${c.id}`), ["remove lookup", "update analog", "keep home", "add fonts"]);
  const text = updateText(p).join("\n");
  assert.match(text, /GOES +The lookup \(lookup\) 1\.0\.0/);
  assert.match(text, /changes +The analog \(analog\) 1\.0\.0 -> 1\.1\.0/);
  assert.ok(text.includes(`to go back to: ${was}`) && text.includes("start at power-on: stays on"), text);
  assert.equal(f.current(), was);
  await f.put(two, p);
  assert.match(f.current(), /^v0\.6\.1-/);

  const three = await planUpdate(f.g, await whole("0.6.2", [await part("home", "1.0.0")], { exchanged: ["home"] }), fw, false);
  assert.deepEqual(three.dropped, [was]);
  assert.match(updateText(three).join("\n"), new RegExp(`GOES +the older version ${was}[^]*exchanged in this file \\(home\\)`));
  await f.g.link.rollback();
  assert.equal(f.current(), was);
});

test("without the power cut fixes nothing is installed for good, only tried", async () => {
  const f = await goggles(), old = await whole("0.6.0", [await part("home", "1.0.0", "a big file")], { fixed: false, without: ["mods/home/assets/big"] });
  await assert.rejects(planUpdate(f.g, old, fw, false), /lacks the fixes for a power cut/);
  const p = await planUpdate(f.g, old, fw, true);
  assert.match(updateText(p).join("\n"), /only in memory[^]*left out of the try: 1 files \(mods\/home\/assets\/big\)[^]*cannot be installed for good/);
  await f.put(old, p);
  const at = join(f.root, "vendor/tinkerglass", f.current(), "mods/home");
  assert.deepEqual(readdirSync(at).sort(), [device.files.mod_release, "home.so"].sort());
  await assert.rejects(planUpdate(f.g, await whole("0.6.1", [await part("home", "1.0.0")]), fw, false), /a try from memory is running/);
});

test("what changed after the preview stops it before the first write", async () => {
  const f = await goggles(), one = await whole("0.6.0", [await part("home", "1.0.0")]), first = await planUpdate(f.g, one, fw, false);
  await f.put(one, first);
  const two = await whole("0.6.1", [await part("home", "1.0.1")]), p = await planUpdate(f.g, two, fw, false), was = f.current();
  await setBootMode(f.g, "on");
  await assert.rejects(f.put(two, p), /changed since the preview/);
  assert.equal(f.current(), was);
});
