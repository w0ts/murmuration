// Session progress and boot start, as the CLI and the web app show them (pure parts).
import assert from "node:assert/strict";
import { test } from "node:test";
import { bootStartNote, bootStartPause, bootStartState, bootStartText, failedStarts, installBootStart, lastBoot } from "../src/bootstart.ts";
import { device } from "../src/contract.ts";
import { SessionMode } from "../src/gen/tinkerglass-control.ts";
import { bootTurnedOff, bootUnconfirmed, enterUsbMode, uninstall, usbSwitchWanted } from "../src/install.ts";
import type { LinkGoggles } from "../src/goggles.ts";
import type { TgdStatus } from "../src/tgd.ts";
import { isRunning, sessionPhase, sessionView, settleLeft, waitHealthy, type WatchOpts } from "../src/session.ts";
import { UsbHeld } from "../src/usb.ts";

/** "a=1 b=2" → { a: 1, b: 2 } */
const kv = (line: string | null | undefined) =>
  Object.fromEntries([...(line ?? "").matchAll(/([a-z_]+)=(-?\d+)/g)].map((m) => [m[1], Number(m[2])])) as Record<string, number>;

// run/session and run/health as tgd's files have them, in the hosts' shape
const st = (p: Partial<TgdStatus> & { info?: string | null; health?: string | null; running?: boolean }): TgdStatus => {
  const { info = null, health = null, running = true, ...rest } = p;
  const i = kv(info), h = kv(health), mode = /mode=(\w+)/.exec(info ?? "")?.[1];
  return {
    ok: true, tgd: "x", installed: true, other_versions: [], boot_start_installed: true, boot_trigger: true,
    armed: false, disabled: false, attempts: 0, attempts_max: 2, build: { current: "b1", installed: "b1" },
    last_boot: null, last_crash: null, stock_ui: "stopped", vendor_ro: true, ram: false, tree: null,
    usb: { enabled: true, active: false, restart: false }, battery: null,
    ...rest,
    session: {
      running,
      info: info ? {
        mode: mode === "boot" ? SessionMode.BOOT : mode === "start" ? SessionMode.START : SessionMode.UNSPECIFIED,
        tgdPid: i.tgd ?? 0, uiPid: i.ui ?? 0, startedMs: i.started ?? 0, healthy: i.healthy === 1,
        dir: /dir=(\S+)/.exec(info)?.[1] ?? "", tgdVersion: "",
      } : null,
      health: health ? { pid: h.pid ?? 0, loaded: h.loaded ?? 0, expected: h.expected ?? -1, frames: h.frames ?? -1, seconds: h.t ?? 0 } : null,
    },
  };
};

test("early running: every module loaded, frames drawn, and the report is this UI's", () => {
  const info = "mode=start tgd=1 ui=50 started=1000 healthy=0";
  assert.equal(isRunning(st({ info, health: "pid=50 loaded=3 expected=3 frames=40 t=10" })), true);
  assert.equal(isRunning(st({ info, health: "pid=50 loaded=2 expected=3 frames=40 t=10" })), false, "a module missing");
  assert.equal(isRunning(st({ info, health: "pid=50 loaded=3 expected=3 frames=0 t=10" })), false, "nothing drawn yet (screens off)");
  assert.equal(isRunning(st({ info, health: "pid=49 loaded=3 expected=3 frames=40 t=30" })), false, "the crashed UI's report");
  assert.equal(isRunning(st({ info, health: "pid=50 loaded=3 expected=3 frames=40 t=10", running: false })), false, "session gone");
  assert.equal(isRunning(st({ info: "mode=start tgd=1 ui=50 started=1000 healthy=1", health: "pid=50 loaded=3 expected=3 frames=0 t=30" })), true, "healthy counts, frames or not");
});

test("phases of a start", () => {
  assert.equal(sessionPhase(null), "ended");
  assert.equal(sessionPhase(st({})), "stopping");
  assert.equal(sessionPhase(st({ info: "ui=5 started=1 healthy=0" })), "starting");
  assert.equal(sessionPhase(st({ info: "ui=5 started=1 healthy=0", health: "pid=5 loaded=1 expected=1 frames=3 t=10" })), "running");
  assert.equal(sessionPhase(st({ info: "ui=5 started=1 healthy=1" })), "healthy");
  assert.equal(sessionView(st({ info: "ui=5 started=77 healthy=0" })).started, 77);
});

test("the settle wait tgd logs, as time left", () => {
  const log = [
    "2026-11-23T10:00:00.000Z I tgd[9] start: starting dji_glasses with 3 module(s)",
    "2026-11-23T10:00:00.100Z I tgd[9] the stock UI started 2000 ms ago; waiting 13000 ms before stopping it",
  ].join("\n");
  const t = Date.parse("2026-11-23T10:00:05.100Z");
  assert.equal(settleLeft(log, t), 8000);
  assert.equal(settleLeft(log, t + 60_000), 0);
  assert.equal(settleLeft(log.split("\n")[0], t), null, "no wait logged");
  // a wait from an earlier start doesn't count
  assert.equal(settleLeft(`${log}\n2026-11-23T10:01:00.000Z I tgd[10] start: starting dji_glasses with 3 module(s)`, t), null);
});

test("boot start note: one text for tg and the app, numbers from the contract", () => {
  const n = bootStartNote();
  assert.match(n.untilOn.items[0], new RegExp(`run ${device.limits.health_check_s} s without`));
  assert.match(n.untilOn.items[0], /^two starts/);
  assert.match(n.untilOn.title, /here$/);
  const text = bootStartText("with tg boot on");
  for (const s of [...n.oneBoot.items, n.untilOn.items[1], n.untilOn.items[2]]) assert.ok(text.includes(s), s);
  assert.match(text, /with tg boot on/);
});

test("boot start at an install: kept, but turned off for an untried build unless that lifts never", () => {
  assert.deepEqual(installBootStart(st({ armed: true }), false), { bootStart: true, turnOff: false });
  assert.deepEqual(installBootStart(st({ armed: true }), true), { bootStart: false, turnOff: true });
  assert.deepEqual(installBootStart(st({ disabled: true }), true), { bootStart: false, turnOff: false });
  assert.throws(() => installBootStart(st({ armed: true, disabled: true }), true), /tg boot never/);
});

test("boot start state: off, on, paused (ladder, firmware update, wiped hook), unavailable", () => {
  assert.equal(bootStartState(st({}), true), "off");
  assert.equal(bootStartState(st({ armed: true }), true), "on");
  assert.equal(bootStartState(st({ armed: true }), false), "unavailable");
  assert.equal(bootStartState(st({ armed: true, attempts: 2 }), true), "paused");
  assert.match(bootStartPause(st({ armed: true, attempts: 2 }))!, /two starts/);
  assert.equal(bootStartState(st({ armed: true, build: { current: "b2", installed: "b1" } }), true), "paused");
  assert.equal(bootStartState(st({ armed: true, boot_trigger: false }), true), "paused");
  assert.equal(bootStartState(st({ armed: true, tree: "/data/tinkerglass/run has mode 755, not 775" }), true), "on");
});

test("the boot start in flight has not failed yet", () => {
  const boot = "mode=boot tgd=1 ui=50 started=1000 healthy=0";
  // tgd counts the boot start when it starts and gives it back at the health check
  assert.equal(failedStarts(st({ armed: true, attempts: 1, info: boot })), 0);
  assert.equal(bootStartState(st({ armed: true, attempts: 1, info: boot }), true), "on");
  // even the last attempt before the ladder pauses may still pass
  assert.equal(failedStarts(st({ armed: true, attempts: 2, info: boot })), 1);
  assert.equal(bootStartPause(st({ armed: true, attempts: 2, info: boot })), null);
  // a manual start counts no attempt: the raised counter is real
  const start = "mode=start tgd=1 ui=50 started=1000 healthy=0";
  assert.equal(failedStarts(st({ armed: true, attempts: 1, info: start })), 1);
  assert.equal(bootStartState(st({ armed: true, attempts: 2, info: start }), true), "paused");
  // no session at all: what is counted failed, failed
  assert.equal(failedStarts(st({ armed: true, attempts: 1, running: false })), 1);
  // a healthy boot session has given its attempt back; never below zero
  assert.equal(failedStarts(st({ armed: true, attempts: 0, info: "mode=boot tgd=1 ui=50 started=1000 healthy=1" })), 0);
});

test("last boot, readable", () => {
  const lb = lastBoot(st({ last_boot: "2026-11-23T08:00:00.000Z ok" }))!;
  assert.equal(lb.tone, "ok");
  assert.equal(lb.at?.toISOString(), "2026-11-23T08:00:00.000Z");
  assert.equal(lastBoot(st({ last_boot: "2026-11-23T08:00:00.000Z bypassed: BACK at power-on" }))!.tone, "idle");
  assert.equal(lastBoot(st({ last_boot: "2026-11-23T08:00:00.000Z failed: crash loop, retrying on the next boot" }))!.tone, "bad");
  assert.equal(lastBoot(st({ last_boot: "2026-11-23T08:00:00.000Z skipped: SELinux switch failed" }))!.text, "Skipped: SELinux switch failed");
  assert.equal(lastBoot(st({ last_boot: "2026-11-23T08:00:00.000Z failed: crash loop" }))!.text, "Failed: crash loop");
  assert.equal(lastBoot(st({ last_boot: "failed without a colon" }))!.text, "Failed without a colon");
  assert.equal(lastBoot(st({ last_boot: "skipped: firmware build changed" }))!.text, "Skipped: the firmware changed");
  assert.equal(lastBoot(st({ last_boot: "failed: boot start paused" }))!.text, "Failed, boot start paused");
  assert.equal(lastBoot(st({ last_boot: "2026-11-23T08:00:00.000Z paused: earlier starts never became healthy" }))!.tone, "bad");
  assert.equal(lastBoot(st({})), null);
});

test("USB switch: wanted in DJI's mode over ADB, not while an older boot.rc waits for a restart", () => {
  const adb = { via: "adb" } as LinkGoggles, usb = { via: "usb" } as LinkGoggles;
  assert.equal(usbSwitchWanted(adb, st({ usb: { enabled: true, active: false, restart: false } })), true);
  assert.equal(usbSwitchWanted(adb, st({ usb: { enabled: true, active: false, restart: true } })), false);
  assert.equal(usbSwitchWanted(adb, st({ usb: { enabled: true, active: true, restart: false } })), false);
  assert.equal(usbSwitchWanted(adb, st({ usb: { enabled: false, active: false, restart: false } })), false);
  assert.equal(usbSwitchWanted(usb, st({ usb: { enabled: true, active: false, restart: false } })), false, "only over ADB");
});

test("USB switch: a link that goes with the switch request is relinked, a refusal keeps it", async () => {
  // fake goggles: what enterUsbMode uses of them
  const goggles = (usb: () => Promise<unknown>, lost: Error | null = null) => {
    const link = { lost, usb, close: async () => {} };
    return { via: "adb", link, status: async () => st({ running: false }) } as unknown as LinkGoggles;
  };
  const gone = new Error("the control link is gone: socket closed");
  const old = goggles(async () => { throw gone; }, gone);
  const fresh = goggles(async () => ({ enabled: true, active: true, config: "tinkerglass", switching: false, message: "" }));
  const lines: string[] = [];
  let relinked = 0;
  const g = await enterUsbMode(old, { log: (s) => lines.push(s), reconnect: async () => { relinked++; return fresh; } });
  assert.equal(g, fresh, "carries on over the new link");
  assert.equal(relinked, 1);
  assert.ok(lines.includes("in the tinkerglass USB mode"), lines.join("\n"));

  const refused = goggles(async () => { throw new Error("USB mode: tgd refused"); });
  assert.equal(await enterUsbMode(refused, { log: () => {}, reconnect: async () => { throw new Error("no relink expected"); } }), refused);
});

test("USB switch: goggles that another program took are given up after two tries, not after a minute", { timeout: 20_000 }, async () => {
  const link = { lost: null, close: async () => {}, usb: async () => ({ enabled: true, active: false, config: "", switching: true, message: "" }) };
  const g = { via: "adb", link, status: async () => st({ running: false }) } as unknown as LinkGoggles;
  let tries = 0;
  await assert.rejects(enterUsbMode(g, { log: () => {}, reconnect: async () => { tries++; throw new UsbHeld("in use by another program"); } }), UsbHeld);
  assert.equal(tries, 2);
});

test("a stop this host sent over the USB link reconnects as ended (ADB at once)", async () => {
  const link = { lost: null as Error | null, close: async () => {},
    stop: async () => { link.lost = new Error("gone"); return { ending: true }; },
    uninstall: async () => { throw new Error("uninstall over the old link"); } };
  const usb = { via: "usb", link, status: async () => st({ running: true }) } as unknown as LinkGoggles;
  const adb = { via: "adb", status: async () => st({ running: false }),
    link: { lost: null, uninstall: async () => ({ message: "uninstalled", uninstalled: { left: 0 } }) } } as unknown as LinkGoggles;
  const asked: unknown[] = [];
  await uninstall(usb, false, { log: () => {}, reconnect: async (o) => { asked.push(o); return adb; } });
  assert.deepEqual(asked, [{ ended: true }]);
});

/** An uninstall over the USB link that stops the session first; after the reconnect the status
 *  answers in turn from `after`. */
async function stopThenUninstall(after: (TgdStatus | null)[]) {
  const link = { lost: null as Error | null, close: async () => {},
    stop: async () => { link.lost = new Error("gone"); return { ending: true }; } };
  const usb = { via: "usb", link, status: async () => st({ running: true }) } as unknown as LinkGoggles;
  let asked = 0;
  const adb = { via: "adb", status: async () => after[Math.min(asked++, after.length - 1)],
    link: { lost: null, uninstall: async () => ({ message: "uninstalled", uninstalled: { left: 0 } }) } } as unknown as LinkGoggles;
  await uninstall(usb, false, { log: () => {}, reconnect: async () => adb });
  return asked;
}

test("a stop over the USB link: no status after the reconnect fails, not a stop", async () => {
  await assert.rejects(stopThenUninstall([null]), /the stop could not be confirmed/);
});

test("a stop over the USB link: a session still reporting running a moment is waited for", async () => {
  const asked = await stopThenUninstall([st({ running: true }), st({ running: true }), st({ running: false })]);
  assert.ok(asked >= 3);
});

test("the boot setting after a settle: confirmed only by a status that shows it", () => {
  assert.match(bootUnconfirmed(null, false)!, /unknown: no status/);
  assert.match(bootUnconfirmed(null, true)!, /unknown: no status/);
  const on = st({ armed: true });
  assert.equal(bootTurnedOff(on, on, {}), false);
  assert.equal(bootTurnedOff(on, on, { bootStartWanted: () => false }), true);
  assert.equal(bootTurnedOff(on, st({ armed: false }), {}), true);
  assert.equal(bootTurnedOff(on, null, {}), true, "an unknown state is no reason to turn it on");
  assert.equal(bootUnconfirmed(st({ armed: false }), false), null);
  assert.equal(bootUnconfirmed(st({ armed: true }), true), null);
  assert.match(bootUnconfirmed(st({ armed: false }), true)!, /boot start off/);
  assert.match(bootUnconfirmed(st({ armed: true }), false)!, /boot start armed/);
});

test("a lost link without a way to reconnect ends the health wait at once", async () => {
  const g = { link: { lost: true, status: () => Promise.reject(new Error("the control link is gone")) } } as unknown as LinkGoggles;
  const t0 = Date.now();
  assert.equal(await waitHealthy(g, { log: () => {}, timeoutMs: 10_000 }), null);
  assert.ok(Date.now() - t0 < 1000);
});

/** The wait against goggles whose looks answer in turn (the last one again and again), on a clock that only the wait moves: what it says, after how long,
 *  and how many looks. `null`: that look gets no answer. */
async function watch(looks: (TgdStatus | null)[], timeoutMs?: number, more: Partial<WatchOpts> = {}) {
  const real = { now: Date.now, setTimeout: globalThis.setTimeout }, t0 = real.now();
  let now = t0, asked = 0;
  const g = { link: { lost: null, status: async () => {
    const s = looks[Math.min(asked++, looks.length - 1)];
    if (!s) throw new Error("no answer");
    return { nowMs: BigInt(now), tgdStatus: { installed: false, otherVersions: [], session: s.session } };
  } }, log: async () => "" } as unknown as LinkGoggles;
  Date.now = () => now;
  globalThis.setTimeout = ((f: () => void, ms = 0) => { now += ms; return real.setTimeout(f, 0); }) as typeof setTimeout;
  try { const s = await waitHealthy(g, { log: () => {}, timeoutMs, ...more }); return { healthy: s?.session.info?.healthy === true, running: !!s?.session.running, ms: now - t0, looks: asked }; }
  finally { Date.now = real.now; globalThis.setTimeout = real.setTimeout; }
}
const UP = st({ info: "mode=start tgd=1 ui=50 started=1000 healthy=0" }), WELL = st({ info: "mode=start tgd=1 ui=50 started=1000 healthy=1" }), GONE = st({ running: false });

test("tgd hands over to its new self: for a moment no session, and that is no end", async () => {
  assert.deepEqual(await watch([UP, GONE, UP, WELL]), { healthy: true, running: true, ms: 3000, looks: 4 });
  assert.equal((await watch([UP, GONE, GONE, GONE, UP, WELL])).healthy, true, "two seconds of it");
  assert.equal((await watch([UP, GONE, GONE, UP, GONE, GONE, UP, WELL])).healthy, true, "not added up: each begins anew");
});

test("a session that has really ended is told after about three seconds", async () => {
  assert.deepEqual(await watch([UP, UP, GONE]), { healthy: false, running: false, ms: 5000, looks: 6 });
  // one that never appeared has its five seconds, as before
  assert.deepEqual(await watch([GONE]), { healthy: false, running: false, ms: 5000, looks: 6 });
});

test("a look without an answer says nothing about the session", async () => {
  assert.equal((await watch([UP, GONE, null, null, null, null, UP, WELL])).healthy, true);
  assert.equal((await watch([UP, GONE, null, GONE])).healthy, false, "it ends all the same");
  assert.equal((await watch([UP, GONE, null, null, null, null, GONE, GONE, UP, WELL])).healthy, true, "what was seen before it is not in a row with what comes");
});

test("the wait ends with its time, also in the middle of a gap", async () => {
  const r = await watch([UP, GONE], 2000);
  assert.ok(!r.healthy && r.ms <= 2000, JSON.stringify(r));
});

/** As `watch`, with what is logged and whether the end is "nobody answers" */
async function silence(looks: (TgdStatus | null)[], timeoutMs?: number) {
  const said: string[] = [];
  let lost = false;
  const r = await watch(looks, timeoutMs, { log: (s) => said.push(s), lost: () => { lost = true; } });
  return { ...r, said, lost };
}
const none = (n: number) => Array<null>(n).fill(null);

test("USB that stays away is told after ten seconds, and waited for: the version may be healthy", async () => {
  const r = await silence([UP, ...none(150), UP, WELL]);
  assert.ok(r.healthy && !r.lost && r.ms > 90_000, JSON.stringify(r));
  assert.deepEqual(r.said.filter((s) => /USB/.test(s)), ["USB lost: replug the cable within 4 minutes. Only the cable: do not switch the goggles off", "USB is back"]);
  assert.ok(r.said.length < 15, "and not every second");
});

test("a link that is away for some seconds, as at every start, is no lost USB", async () => {
  const r = await silence([UP, ...none(8), UP, WELL]);
  assert.ok(r.healthy && !r.said.some((s) => /USB/.test(s)), r.said.join("\n"));
});

test("USB that is back late, and the goggles began anew: they have the time of a start", async () => {
  const late = [UP, ...none(234), ...Array<TgdStatus>(60).fill(UP)];
  const r = await silence([...late, WELL]);
  assert.ok(r.healthy && !r.lost && r.ms > 290_000, JSON.stringify(r));
  const never = await silence(late);
  assert.ok(!never.healthy && !never.lost && never.ms >= 320_000 && never.ms <= 330_000, "and not for ever");
  assert.ok((await silence([UP, ...none(14), UP], 20_000)).ms <= 20_000, "a time that was given stays");
});

test("USB is back before the goggles, which began anew, have a session: that is no end", async () => {
  // measured: tgd starts about 14 s after power-on; ADB may be there before
  const r = await silence([UP, ...none(60), ...Array<TgdStatus>(15).fill(GONE), UP, WELL]);
  assert.ok(r.healthy && !r.lost, JSON.stringify(r));
  const ended = await silence([UP, ...none(60), GONE]);
  assert.ok(!ended.healthy && !ended.lost && ended.ms >= 80_000 && ended.ms <= 83_000, `none comes: told after 20 s, ${JSON.stringify(ended)}`);
  const seen = await silence([UP, ...none(60), UP, GONE]);
  assert.ok(!seen.healthy && seen.ms <= 67_000, `one that is seen and ends: at once, as ever, ${JSON.stringify(seen)}`);
  assert.equal((await silence([UP, ...none(6), GONE])).ms, 10_000, "a short silence is no new start");
});

test("each time without an answer is counted by itself", async () => {
  const r = await silence([UP, ...none(6), UP, ...none(6), UP, WELL]);
  assert.ok(r.healthy && !r.said.some((s) => /USB/.test(s)), r.said.join("\n"));
});

test("USB that never comes back: nobody knows, after four minutes; a time that was given stays", async () => {
  const r = await silence([UP, null]);
  assert.ok(r.lost && !r.healthy && r.ms >= 240_000 && r.ms <= 245_000, JSON.stringify(r));
  const short = await silence([UP, null], 20_000);
  assert.ok(short.lost && short.ms <= 20_000);
  const late = await silence([UP, UP, UP, null, UP], 3000);
  assert.ok(!late.lost && late.running, "one look missed at the very end is no lost USB");
  assert.equal((await silence([UP, GONE])).lost, false, "a session that ended is another thing");
});
