// The cable pulled in the middle of `tg update`, with the real computer side and the goggles' real server: at 60 places of the
// transfer and at several moments of each step after it. Then: switched off and on, and plugged in again for the same update.
import * as fs from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { FakeGoggles } from "../../../forks/tinkerglass/host/core/test/fake.ts";
import { connectAdb } from "../../../forks/tinkerglass/host/core/src/adblink.ts";
import { sha256Hex } from "../../../forks/tinkerglass/host/core/src/bundle.ts";
import { firmwareInfo } from "../../../forks/tinkerglass/host/core/src/contract.ts";
import { LinkGoggles } from "../../../forks/tinkerglass/host/core/src/goggles.ts";
import { install, type Step } from "../../../forks/tinkerglass/host/core/src/install.ts";
import { Role, type Pipe } from "../../../forks/tinkerglass/host/core/src/link.ts";
import { connected } from "../../../forks/tinkerglass/host/core/src/selinux.ts";
import { watchTiming } from "../../../forks/tinkerglass/host/core/src/session.ts";
import { planUpdate, sameAsPlanned } from "../../../forks/tinkerglass/host/core/src/update.ts";
import { partsOf, type Whole } from "../../../forks/tinkerglass/host/core/src/whole.ts";
import { reap } from "../../../forks/tinkerglass/host/leftovers.ts";
import { copyAll, current, damage, powerOn, run, type Version } from "./goggles.mts";

const FW = firmwareInfo("01.00.1600"), PLACES = 60, OUT = "the cable is out";
/** Milliseconds after a step began. */
const MOMENTS: Partial<Record<Step, number[]>> = { prepare: [0], commit: [0, 5, 20, 40, 80, 150, 300, 600], start: [0, 30, 100, 300], health: [0, 100, 300, 600], finish: [0, 5, 20, 50, 100] };
export const PULLS = [...Array.from({ length: PLACES }, (_, i) => `transfer ${i}`), ...Object.entries(MOMENTS).flatMap(([s, all]) => all.map((ms) => `${s} ${ms}`))];
watchTiming.pollMs = 100;

class Cable extends FakeGoggles {
  sent = 0; limit = Infinity; private out = false; private pipes: Pipe[] = [];
  unplug(): void { this.out = true; for (const p of this.pipes) p.close().catch(() => {}); }
  plug(): void { this.out = false; this.limit = Infinity; this.pipes = []; }
  private check(): void { if (this.out) throw new Error(OUT); }
  override async sh(cmd: string) { this.check(); return super.sh(cmd); }
  override async push(path: string, data: Uint8Array) { this.check(); return super.push(path, data); }
  override async connectServer(cmd: string, ready: string, socket: string, ms: number): Promise<Pipe> {
    this.check();
    const p = await super.connectServer(cmd, ready, socket, ms);
    this.pipes.push(p);
    const send = async (x: Uint8Array) => {
      if (this.sent + x.length > this.limit) { await p.send(x.slice(0, this.limit - this.sent)).catch(() => {}); this.unplug(); }
      this.check(); this.sent += x.length;
      return p.send(x);
    };
    return { recv: () => p.recv(), close: () => p.close(), send };
  }
}

export interface Pull { key: string; d: string; from: string; link: string; whole: Whole; version: Version; known: Version[] }

/** As `tg update` does it. Empty: it worked. */
async function updated(c: Cable, o: Pull, onStep: (s: Step) => void): Promise<string> {
  const data = new Uint8Array(fs.readFileSync(o.link)), server = { data, sha256: await sha256Hex(data) };
  const link = async () => new LinkGoggles(await connectAdb(c, server, Role.CLI, "rehearsal"), "adb");
  let g = await link();
  const p = await planUpdate(g, o.whole, FW, false);
  const r = await install(g, p.bundle, { mods: partsOf(p.bundle).map((m) => m.manifest.id), bootStart: p.bootStart }, { firmware: FW, target: "vendor", log: () => {}, step: onStep,
    reconnect: link, reconnected: (n) => { g = n; }, preflight: () => sameAsPlanned(g, o.whole, FW, p), healthTimeoutMs: 20_000 });
  await g.link.close().catch(() => {});
  return r.ok ? "" : r.error ?? "not ok";
}

export async function pulled(o: Pull): Promise<{ key: string; odd: boolean }> {
  const { d, known, version } = o, [at, much] = o.key.split(" "), size = version.plan.files.reduce((sum, f) => sum + f.data.length, 0);
  copyAll(o.from, d);
  fs.writeFileSync(join(d, "data/tinkerglass/state/usb_mode"), "off\n");
  const c = new Cable(d); c.env = { TG_TEST_HEALTH_MS: "300", TG_TEST_SET_LASTED_MS: "0", TG_TEST_BYPASS_MS: "50" };
  await connected(c);
  let wasPulled = false;
  const first = await updated(c, o, (s) => {
    if (at === "transfer" && s === "upload") { wasPulled = true; c.limit = c.sent + Math.floor(((Number(much) + 0.5) / PLACES) * size); }
    if (at === s) { wasPulled = true; void sleep(Number(much)).then(() => c.unplug()); }
  }).catch((e: Error) => e.message || "failed");
  await sleep(1500);                                   // what the goggles began, they end
  const off = `${d}-off`, back = `${d}-back`; copyAll(d, off); copyAll(d, back);
  const on = await powerOn(off, known), withBack = await powerOn(back, known, true), bad = damage(off, known);
  for (const x of [off, back]) fs.rmSync(x, { recursive: true, force: true });
  c.unplug(); c.plug();
  const again = await updated(c, o, () => {}).catch((e: Error) => e.message), is = known.find((v) => v.plan.dir === current(d))?.name;
  run(d, version, ["stop"]);
  for (const s of c.servers) s.kill();
  reap(d);
  const end = await powerOn(d, known), ours = known.some((v) => on === `ours ${v.name}`);
  return { key: `${at}: the computer ${first ? "says it failed" : "was done already"}; off and on: ${on}; Back: ${withBack}${bad ? `; ${bad}` : ""}; plugged in again: ${again || `updated to ${is}`}; then ${end}`,
    odd: !wasPulled || !ours || !withBack.startsWith("DJI") || !!bad || !!again || end !== `ours ${version.name}` };
}
