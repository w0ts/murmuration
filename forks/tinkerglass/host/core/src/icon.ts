// Icon files, "NC01" as they are and "NC02" in runs (device/sdk/tg_icon.h reads both): a try from memory has a size limit.
import { sha256Hex, type Bundle, type FileEntry } from "./bundle.ts";
import { device } from "./contract.ts";
import { partAgain } from "./whole.ts";

const HEAD = 12, MOST = 128;

/** The same icon in runs; anything that is not a whole NC01 file comes back as it is. */
export function packIcon(raw: Uint8Array): Uint8Array {
  if (raw.length < HEAD || String.fromCharCode(...raw.subarray(0, 4)) !== "NC01") return raw;
  const view = new DataView(raw.buffer, raw.byteOffset, raw.length), count = view.getUint32(4, true) * view.getUint32(8, true);
  if (raw.length !== HEAD + count * 4) return raw;
  const pixel = (i: number) => view.getUint32(HEAD + i * 4), bytes = (from: number, n: number) => raw.subarray(HEAD + from * 4, HEAD + (from + n) * 4);
  const parts: Uint8Array[] = [new TextEncoder().encode("NC02"), raw.subarray(4, HEAD)];
  for (let i = 0; i < count;) {
    let n = 1;
    while (i + n < count && n < MOST && pixel(i + n) === pixel(i)) n++;
    const same = n > 1;
    if (!same) while (i + n < count && n < MOST && (i + n + 1 === count || pixel(i + n) !== pixel(i + n + 1))) n++;
    parts.push(Uint8Array.of((same ? MOST : 0) + n - 1), bytes(i, same ? 1 : n));
    i += n;
  }
  const out = new Uint8Array(parts.reduce((sum, p) => sum + p.length, 0));
  parts.reduce((at, p) => { out.set(p, at); return at + p.length; }, 0);
  return out.length < raw.length ? out : raw;
}

/** The bundle with its icons in runs, and their new sizes and sums in its lists. */
export async function packIcons(bundle: Bundle): Promise<Bundle> {
  const files = new Map(bundle.files);
  const entry = async (f: FileEntry): Promise<FileEntry> => {
    if (!f.path.endsWith(".rgba")) return f;
    const data = packIcon(bundle.files.get(f.path)!);
    files.set(f.path, data);
    return { ...f, size: data.length, sha256: await sha256Hex(data) };
  };
  const mods = await Promise.all(bundle.meta.mods.map(async (m) => {
    if (!m.files.some((f) => f.path.endsWith(".rgba"))) return m;
    if (!bundle.files.has(`mods/${m.manifest.id}/${device.files.mod_release}`)) return { ...m, files: await Promise.all(m.files.map(entry)) };
    const again = await partAgain(bundle, m, (path, data) => path.endsWith(".rgba") ? packIcon(data) : data); // it has a list of its own
    for (const [path, data] of again.files) files.set(path, data);
    return again.part;
  }));
  const runtime = { ...bundle.meta.runtime, files: await Promise.all(bundle.meta.runtime.files.map(entry)) };
  return { ...bundle, files, meta: { ...bundle.meta, runtime, mods } };
}
