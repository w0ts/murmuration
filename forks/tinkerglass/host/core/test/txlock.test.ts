// Every way to the goggles goes through makePlan: a file by hand, a single plugin, tg dev, the web page.
import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { sha256Hex, type Bundle, type FileEntry } from "../src/bundle.ts";
import { device, firmwareInfo } from "../src/contract.ts";
import { backendOf } from "../src/backend.ts";
import type { Device } from "../src/device.ts";
import { installFlat } from "../src/flatinstall.ts";
import type { LinkGoggles } from "../src/goggles.ts";
import { install, type InstallOpts } from "../src/install.ts";
import { validateManifest } from "../src/mod/manifest.ts";
import { makePlan } from "../src/plan.ts";

const closed = "fpvos-tx-lock 1 closed", open = "fpvos-tx-lock 1 open", before = process.env.BENCH_TX;
afterEach(() => { if (before === undefined) delete process.env.BENCH_TX; else process.env.BENCH_TX = before; });

/** The goggles in it are touched by nothing: what comes as far as them says so. */
const TOUCHED = "the goggles were touched";
const goggles = new Proxy({}, { get: () => { throw new Error(TOUCHED); } });

async function made(view: string, core: string) {
  const files = new Map<string, Uint8Array>();
  const entry = async (path: string, text: string, label: FileEntry["label"]): Promise<FileEntry> => {
    const data = new TextEncoder().encode(text);
    files.set(path, data);
    return { path, sha256: await sha256Hex(data), size: data.length, mode: label === "exec" ? "0755" : "0644", label };
  };
  const manifest = validateManifest({ schema: 2, id: "fpvos", name: "fpvOS", version: "1.0.0", summary: "s",
    build: { bins: { fpvos_view: { src: ["v.c"] } } }, assets: ["assets/fpvos_l1c_standalone.bin"] });
  const meta: Bundle["meta"] = { schema: 2, name: "tinkerglass", version: "0.1.0", sdk: device.sdk,
    runtime: { files: [await entry("bin/tgd", "tgd", "exec"), await entry("lib/loader.so", "loader", "lib"), await entry("boot.rc", "rc", "file")] },
    mods: [{ manifest, files: [await entry("mods/fpvos/bin/fpvos_view", view, "exec"), await entry("mods/fpvos/assets/fpvos_l1c_standalone.bin", core, "file")] }] };
  return { meta, files };
}
async function plan(view: string, core: string) {
  const bundle = await made(view, core);
  return (mods: string[]) => makePlan(bundle, { mods, bootStart: false }, null);
}

test("no install is planned with an fpvOS that could transmit", async () => {
  delete process.env.BENCH_TX;
  assert.deepEqual((await (await plan(closed, closed))(["fpvos"])).warnings, []);
  for (const [view, core] of [["old", closed], [closed, "old"], [open, open], [closed + open, closed]] as const)
    await assert.rejects((await plan(view, core))(["fpvos"]), /could transmit/);
  assert.equal((await (await plan(open, open))([])).mods.length, 0);    // not chosen: it does not go there
});

test("for the heat bench it is, and the plan says so", async () => {
  process.env.BENCH_TX = "1";
  assert.match((await (await plan(open, open))(["fpvos"])).warnings.join(), /CAN TRANSMIT/);
});

test("into /vendor it never goes, for the heat bench neither", async () => {
  const to = async (target: "ram" | "vendor", word: string) => install(goggles as LinkGoggles, await made(word, word), { mods: ["fpvos"], bootStart: false },
    { target, firmware: firmwareInfo(null), log: () => {} } as unknown as InstallOpts);
  process.env.BENCH_TX = "1";
  await assert.rejects(to("vendor", open), /never goes into .vendor/);
  await assert.rejects(to("ram", open), new RegExp(TOUCHED));             // on its way: the bench loads into memory
  await assert.rejects(to("vendor", closed), new RegExp(TOUCHED));
  delete process.env.BENCH_TX;
  await assert.rejects(to("ram", open), /could transmit/);
  process.env.BENCH_TX = "1";
  await assert.rejects(installFlat(goggles as Device, await made(open, open), { mods: ["fpvos"], bootStart: false }, firmwareInfo("01.00.0900", "zv300"), async () => {}), /never goes into .vendor/);
  const n3 = { target: "vendor", firmware: firmwareInfo("01.00.0900", "zv300"), log: () => {} } as unknown as InstallOpts;
  await assert.rejects(backendOf(n3.firmware).install(goggles as LinkGoggles, await made(open, open), { mods: ["fpvos"], bootStart: false }, n3), /never goes into .vendor/);
});
