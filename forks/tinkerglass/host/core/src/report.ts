// The support report: every log of tinkerglass, every level, in one JSON file. The web app's
// "Copy report"/"Download report" and `tg logs --report` write it, through the control protocol.
// Names of networks and drones, addresses, serial numbers, positions and passwords are left out where they are recognised
// (private-lines.ts, as for the diagnostics): here on the host, so the goggles only read a few small files more.
import { devPath, device } from "./contract.ts";
import type { LinkGoggles } from "./goggles.ts";
import { readKnown } from "./known-names.ts";
import { Known, withoutPrivate, withoutPrivateLines } from "./private-lines.ts";
import type { TgdStatus } from "./tgd.ts";

export interface Report {
  report: 2;
  created: string;
  /** who made it: "web 0.1.0 (abc123)", "tg 0.1.0" */
  client: string;
  /** the host's browser and OS families (reportEnvironment), or Node's platform for tg */
  platform?: string;
  firmware: string | null;
  selinux: string;
  status: TgdStatus | null;
  /** every log the platform keeps, every level, a string per line; rotated copies included */
  logs: Record<string, string[]>;
  /** how many lines of `logs` were about something private and are left out */
  left_out: number;
  /** the host's own log (the browser's USB/ADB steps), when the caller has one */
  host?: string[];
}

/** Both rotations of tinkerglass.log (tgd caps each at the contract's log_bytes, so "all" fits). */
const ALL_LINES = Math.ceil((2 * device.limits.log_bytes) / 40);

const text = (b: Uint8Array | null) => (b ? new TextDecoder().decode(b) : "");
const linesOf = (t: string) => t.replace(/\r?\n$/, "").split(/\r?\n/);

/** Without what is recognised as private. Also for a report without goggles: then no names are known. */
export function shareable(report: Omit<Report, "left_out">, known: Known = new Known()): Report {
  let leftOut = 0;
  const clean = (lines: string[]) => {
    const { text, dropped } = withoutPrivateLines(lines.join("\n"), known);
    leftOut += dropped;
    return linesOf(text);
  };
  const logs = Object.fromEntries(Object.entries(report.logs).map(([name, lines]) => [name, clean(lines)]));
  return { ...withoutPrivate({ ...report, logs: {} }, known), logs, left_out: leftOut };
}

async function knownOn(g: LinkGoggles): Promise<Known> {
  return (await readKnown((cmd) => g.link.shellExec(cmd), async (file, max) => text(await g.readFile(file, max)))).known;
}

/** Fails when the names that are known on the goggles cannot be read. */
export async function collectReport(g: LinkGoggles, o: { client: string; platform?: string; firmware: string | null; status: TgdStatus | null; host?: string[] }): Promise<Report> {
  const known = await knownOn(g);
  const logs: Record<string, string[]> = { "tinkerglass.log": linesOf(await g.log(ALL_LINES).catch((e) => `(unreadable: ${e})`)) };
  const files = [
    ...["pcdisplay", "screencast"].flatMap((mod) => {
      const bridge = devPath("run", `${mod}/${device.files.bridge_log}`);
      return [`${bridge}.1`, bridge];
    }),
    ...["last_crash", "last_boot"].map((f) => devPath("state", f)),
  ];
  for (const p of files) {
    const t = text(await g.readFile(p).catch(() => null));
    if (t) logs[p.split("/").slice(-2).join("/")] = linesOf(t);
  }
  const enforce = text(await g.readFile("/sys/fs/selinux/enforce").catch(() => null)).trim();
  return shareable({
    report: 2,
    created: new Date().toISOString(),
    client: o.client,
    platform: o.platform,
    firmware: o.firmware,
    selinux: enforce === "0" ? "Permissive" : enforce === "1" ? "Enforcing" : "unknown",
    status: o.status,
    logs,
    host: o.host,
  }, known);
}
