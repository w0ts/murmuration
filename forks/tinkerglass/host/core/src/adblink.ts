// The control protocol over ADB: the host runs its own bundle's core.link on the goggles
// (`tinkerglass_link --socket <name>`, in the temp folder) and speaks the same frames on its
// abstract socket (adb forward, or WebADB's own socket) as on the USB mode's control interfaces.
// The server is always the host's version, so there is no protocol to match; it works with
// nothing installed, a broken install or an older one. It makes SELinux permissive before it
// serves, and refuses with `enforcing` (exit 3) when that does not take.
import type { Bundle } from "./bundle.ts";
import { device } from "./contract.ts";
import { pushFile, shOk, shq, type Device } from "./device.ts";
import { ControlLink, type Role } from "./link.ts";
import { StaysEnforcing } from "./selinux.ts";

/** The server program of a bundle and its sha256 (from the bundle's file list). */
export interface Server { data: Uint8Array; sha256: string }

export function serverOf(bundle: Bundle): Server {
  const path = device.files.link;
  const entry = [...bundle.meta.runtime.files, ...bundle.meta.mods.flatMap((m) => m.files)].find((f) => f.path === path);
  const data = bundle.files.get(path);
  if (!entry || !data) throw new Error(`the bundle ${bundle.meta.version} has no ${path}`);
  return { data, sha256: entry.sha256 };
}

/** Where a server lives on the goggles: one folder per build, so hosts of other versions keep theirs. */
export const serverPath = (sha256: string) => `${device.paths.tmp}/host-${sha256.slice(0, 16)}/tinkerglass_link`;

const hex = (n: number) => [...crypto.getRandomValues(new Uint8Array(n))].map((b) => b.toString(16).padStart(2, "0")).join("");

/** The sum of the program at `bin`, "" when it is missing or not executable, after its folders and the program were given
 *  to root, from the outside in: adbd makes what it writes system's, whose programs could otherwise put another one there
 *  between the check and the start. Where that is refused `say` hears of it, and it goes on. A link is never followed. */
async function rootsSum(dev: Device, bin: string, say: (line: string) => void): Promise<string> {
  const own = `own() { if [ -L "$2" ]; then echo "link $2"; exit 1; fi; [ -e "$2" ] || return 0; ` +
    `chown -h 0:0 "$2" 2>/dev/null; chmod "$1" "$2" 2>/dev/null; [ "$(stat -c %u "$2")" = 0 ] || echo "owner $2"; }`;
  const folder = bin.slice(0, bin.lastIndexOf("/"));
  const { out } = await dev.sh(`(${own}; own 755 ${shq(device.paths.tmp)}; own 755 ${shq(folder)}; own go-w ${shq(bin)}; [ -x ${shq(bin)} ] && sha256sum ${shq(bin)})`);
  const link = /^link (.+)$/m.exec(out);
  if (link) throw new Error(`${link[1]} on the goggles is a link, which we never make: not used. Delete it first`);
  for (const [, path] of out.matchAll(/^owner (.+)$/gm)) say(`${path} on the goggles could not be given to root: another program could change it`);
  return /^([0-9a-f]{64})\s/m.exec(out)?.[1] ?? "";
}

/** Push the server unless this build is there intact (under another name first, so an upload that
 *  was cut off is never run), start it and say hello. The server empties the temp folder of an
 *  earlier boot when it starts (tgc_tmp_dir), keeping itself, and removes other builds' copies:
 *  so nothing else of ours is written there before it runs. */
export async function connectAdb(dev: Device, server: Server, role: Role, client: string, say: (line: string) => void = console.warn): Promise<ControlLink> {
  if (!dev.connectServer) throw new Error(`${dev.label}: cannot reach a server on the goggles`);
  const bin = serverPath(server.sha256);
  // checked, not just found: a damaged copy (a full disk, someone's test) would fail every read
  // until the next boot empties the folder
  if (await rootsSum(dev, bin, () => {}) !== server.sha256) {
    const part = `${bin}.${hex(4)}`;
    await pushFile(dev, part, server.data, 0o755);
    await shOk(dev, `mv -f ${shq(part)} ${shq(bin)}`);
  }
  // the last thing before the start, also for what was just pushed
  if (await rootsSum(dev, bin, say) !== server.sha256) throw new Error(`${bin} on the goggles is not the program that was sent: not started`);
  const socket = `tinkerglass-${hex(8)}`;
  let pipe;
  try {
    pipe = await dev.connectServer(`${shq(bin)} --socket ${socket}`, `listening ${socket}`, socket, 15_000);
  } catch (e) {
    // the server's own refusal: its last line, before it exits
    if (/(^|[\s:])enforcing\s*$/.test(e instanceof Error ? e.message : String(e))) throw new StaysEnforcing(dev.firmware);
    throw e;
  }
  const link = new ControlLink(pipe);
  try {
    await link.hello(role, client, 10_000);
  } catch (e) {
    await pipe.close().catch(() => {});
    throw new Error(`the goggles' server over ADB: ${e instanceof Error ? e.message : e}`);
  }
  return link;
}
