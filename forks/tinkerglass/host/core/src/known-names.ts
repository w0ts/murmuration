// The names and serial numbers that are known on these goggles, to find them in a report (private-lines.ts). They go nowhere else.
import { device } from "./contract.ts";
import type { ShellResult } from "./device.ts";
import { Known } from "./private-lines.ts";

const HOME_DATA = `${device.paths.data_root}/data/home`;
/** Where names of networks, drones and the devices near by are kept, and how to read them. Only to find them elsewhere. */
const NAME_FILES: readonly (readonly [string, (text: string) => string[]])[] = [
  ...[
    `${device.paths.config}/network.conf`,
    ...[device.paths.run, `${device.paths.data_root}/data`].flatMap((d) => [`${d}/network/hostapd.conf`, `${d}/network/wpa_supplicant.conf`]),
    "/data/misc/wifi/hostapd.conf",
    "/data/misc/wifi/wpa_supplicant.conf",
  ].map((f) => [f, namesInConfig] as const),
  // the copies of a damaged one, and one that was not finished, may have names that are in no other (os/sys, aside.rs)
  ...["json", "broken", "broken2", "new"].map((end) => [`${device.paths.data_root}/data/core/choices.${end}`, namesInChoices] as const),
  ...[device.paths.run, `${device.paths.data_root}/data`].flatMap((d) => [
    [`${d}/network/last`, (text: string) => text.split(/\r?\n/).flatMap((l) => [l, l.replace(/^\w+=/, "")])] as const,
    // until, hardware address, address, name, id
    [`${d}/network/dnsmasq.leases`, (text: string) => [...text.matchAll(/^\d+ [0-9a-f:]{17} \S+ (\S+)/gim)].map((m) => m[1])] as const,
  ]),
  [`${HOME_DATA}/aircraft`, namesOfDrones],
];
/** Copies of a damaged list, with drones that may be in no list any more: .broken, .broken2 to .broken99 (mods/home, notes.rs). */
const COPY_RE = /^aircraft\.broken\d{0,2}$/;
/** Of each of them. */
const NAME_FILE_MAX = 256 * 1024;
const SERIAL_PROP_RE = /^\[[^\]]*(?:serial|\bsn\b|imei|_sn\b)[^\]]*\]:\s*\[(.+)\]$/gim;

/** name=x, ssid="x", and as wpa_supplicant writes one with other letters: ssid=78 (its bytes) or P"x". */
function namesInConfig(text: string): string[] {
  return [...text.matchAll(/^[ \t]*(?:[\w-]*ssid[\w-]*|name)[ \t]*=[ \t]*(.*?)[ \t\r]*$/gim)].flatMap(([, raw]) => {
    const inner = /^P?"(.*)"$/.exec(raw)?.[1] ?? raw;
    const isHex = /^(?:[0-9a-f]{2})+$/i.test(raw);
    return [raw, inner, inner.replace(/\\(["\\])/g, "$1"), ...(isHex ? [new TextDecoder().decode(Uint8Array.from(raw.match(/../g)!, (b) => Number.parseInt(b, 16)))] : [])];
  });
}

/** Of every plugin: also the goggles' own name, which is their network's. */
function namesInChoices(text: string): string[] {
  const of = (value: unknown, key: string): string[] => {
    if (typeof value === "string") return /ssid|name/i.test(key) ? [value] : [];
    if (value === null || typeof value !== "object") return [];
    return Object.entries(value).flatMap(([k, v]) => of(v, Array.isArray(value) ? key : k));
  };
  try {
    return of(JSON.parse(text), "");
  } catch {
    // damaged: what still looks like a name, also one that is cut off
    return [...text.matchAll(/"[^"]*(?:ssid|name)[^"]*"\s*:\s*"((?:[^"\\\0]|\\[^\0])*)/gi)].map((m) => m[1].replace(/\\(.)/g, "$1"));
  }
}

/** craft=analog|R5|Name, paired=1|0|Id (mods/home, fleet.rs). */
function namesOfDrones(text: string): string[] {
  return [...text.matchAll(/^(?:craft|last|paired)=[^|\r\n]*\|[^|\r\n]*\|([^\r\n]*)/gm)].map((m) => m[1]);
}

/** Before anything else of a report is read: without the names there is none, as they would stay in it unseen.
 *  `sh`: a shell on the goggles. `read`: a file's first `max` bytes as text, "" only when it is not there.
 *  `props`: what getprop said. */
export async function readKnown(sh: (cmd: string) => Promise<ShellResult>, read: (file: string, max: number) => Promise<string>): Promise<{ known: Known; props: string }> {
  const need = async <T>(what: string, get: () => Promise<T>): Promise<T> => {
    try {
      return await get();
    } catch (e) {
      throw new Error(`no report made, ${what} not readable: ${e instanceof Error ? e.message : String(e)}`, { cause: e });
    }
  };
  const props = await need("getprop", async () => {
    const r = await sh("getprop 2>/dev/null");
    if (r.code !== 0) throw new Error(`code ${r.code}`);
    return r.out;
  });
  const names: string[] = [...props.matchAll(SERIAL_PROP_RE)].map((m) => m[1]);
  const beside = await need(HOME_DATA, async () => {
    const r = await sh(`if [ -d ${HOME_DATA} ]; then ls ${HOME_DATA}; fi`);
    if (r.code !== 0) throw new Error(`code ${r.code}`);
    return r.out.split(/\r?\n/).filter((name) => COPY_RE.test(name));
  });
  for (const [file, namesIn] of [...NAME_FILES, ...beside.map((name) => [`${HOME_DATA}/${name}`, namesOfDrones] as const)]) names.push(...namesIn(await need(file, () => read(file, NAME_FILE_MAX))));
  return { known: new Known(names), props };
}
