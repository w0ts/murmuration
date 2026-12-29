// What can be on the disks after a power cut, from the notes of shim.c. A disk is a map: path -> what is there.
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import { dirname, join } from "node:path";

export const DISKS = ["vendor", "data", "cache"] as const;
type Disk = (typeof DISKS)[number];
/** `from`: a file with these contents; none: empty */
interface Thing { kind: "file" | "dir" | "link"; mode: number; from?: string; to?: string }
type Tree = ReadonlyMap<string, Thing>;
type Disks = Record<Disk, Tree>;
interface Op { n: number; op: string; path: string; extra: string }
export interface State { disks: Disks; at: string[] }

const APART = /^\/data\/tinkerglass\/(log|run|stage|tmp)(\/|$)/;       // cleared at a start, or only for reading
export const sha = (b: Buffer | string) => createHash("sha256").update(b).digest("hex");
const hashes = new Map<string, string>();
/** Kept by name: the files it is asked about do not change while it is asked. */
const shaOf = (path: string) => { const had = hashes.get(path); if (had) return had; const h = sha(fs.readFileSync(path)); hashes.set(path, h); return h; };
const EMPTY = sha("");

function readTree(root: string, disk: Disk): Tree {
  const out = new Map<string, Thing>();
  const walk = (path: string) => {
    if (APART.test(path)) return;
    const real = join(root, path), st = fs.lstatSync(real, { throwIfNoEntry: false });
    if (!st) return;
    const mode = st.mode & 0o7777;
    if (st.isSymbolicLink()) { out.set(path, { kind: "link", mode, to: fs.readlinkSync(real) }); return; }
    if (!st.isDirectory()) { out.set(path, { kind: "file", mode, from: real }); return; }
    out.set(path, { kind: "dir", mode });
    for (const name of fs.readdirSync(real).sort()) walk(`${path}/${name}`);
  };
  walk(`/${disk}`);
  return out;
}
export const readDisks = (root: string): Disks => ({ vendor: readTree(root, "vendor"), data: readTree(root, "data"), cache: readTree(root, "cache") });

const keys = new WeakMap<Tree, string>();
function keyOf(tree: Tree): string {
  const had = keys.get(tree);
  if (had) return had;
  const key = sha([...tree].map(([p, t]) => `${p} ${t.kind} ${t.kind === "link" ? t.to : t.mode} ${t.kind === "file" ? (t.from ? shaOf(t.from) : EMPTY) : ""}`).sort().join("\n"));
  keys.set(tree, key);
  return key;
}
export const same = (a: Tree, b: Tree) => keyOf(a) === keyOf(b);

const within = (path: string, top: string) => path === top || path.startsWith(top + "/");

function moved(tree: Tree, from: string, to: string): Tree {
  const rest = [...tree].filter(([p]) => !within(p, from) && !within(p, to));
  return new Map([...rest, ...[...tree].filter(([p]) => within(p, from)).map(([p, t]): [string, Thing] => [to + p.slice(from.length), t])]);
}
function exchanged(tree: Tree, a: string, b: string): Tree {
  return new Map([...tree].map(([p, t]) => [within(p, a) ? b + p.slice(a.length) : within(p, b) ? a + p.slice(b.length) : p, t]));
}
function after(tree: Tree, o: Op, notes: string): Tree {
  const had = tree.get(o.path), mode = parseInt(o.extra, 8);
  switch (o.op) {
    case "create": return new Map(tree).set(o.path, { kind: "file", mode });
    case "write": return new Map(tree).set(o.path, { kind: "file", mode: had?.mode ?? 0o644, from: join(notes, String(o.n)) });
    case "mkdir": return new Map(tree).set(o.path, { kind: "dir", mode });
    case "symlink": return new Map(tree).set(o.path, { kind: "link", mode: 0o777, to: o.extra });
    case "mode": return had ? new Map(tree).set(o.path, { ...had, mode }) : tree;
    case "remove": return new Map([...tree].filter(([p]) => !within(p, o.path)));
    case "rename": if (o.extra === "?") throw new Error(`${o.path}: comes from another disk`); return moved(tree, o.extra, o.path);
    case "exchange": return exchanged(tree, o.extra, o.path);
    default: return tree;
  }
}

export function readOps(notes: string): Op[] {
  const text = fs.existsSync(join(notes, "log")) ? fs.readFileSync(join(notes, "log"), "utf8") : "";
  return text.split("\n").filter(Boolean).map((l) => { const [n, op, path, extra] = l.split("\t"); return { n: +n, op, path, extra }; });
}

/** Every state a cut can leave, each once: all written; the contents that no fsync covered lost; each disk as it was at its last
 *  sync, the others newer. Also what the disks are at the end, to compare with the real ones. */
export function statesOf(before: Disks, notes: string): { ops: Op[]; states: State[]; end: Disks } {
  hashes.clear();      // the same names, but of another case
  const ops = readOps(notes), all = new Map<string, State>();
  let now = before, synced = before, open = new Set<string>();
  const add = (disks: Disks, at: string) => {
    const key = DISKS.map((d) => keyOf(disks[d])).join(), had = all.get(key);
    if (had) had.at.push(at); else all.set(key, { disks, at: [at] });
  };
  add(before, "before the first write");
  for (const o of ops) {
    const disk = o.path.split("/")[1] as Disk;
    if (o.op !== "sync") now = { ...now, [disk]: after(now[disk], o, notes) };
    if (o.op === "write" || o.op === "create") open.add(o.path);
    if (o.op === "remove") open = new Set([...open].filter((p) => !within(p, o.path)));
    if (o.op === "rename") open = new Set([...open].map((p) => (within(p, o.extra) ? o.path + p.slice(o.extra.length) : p)));
    if (o.op === "fsync") open.delete(o.path);
    if (o.op === "syncfs") open = new Set([...open].filter((p) => !within(p, `/${disk}`)));
    if (o.op === "sync") { open.clear(); synced = now; }
    if (o.op === "syncfs" || o.op === "fsync") synced = { ...synced, [disk]: now[disk] };
    const at = `${o.n} ${o.op} ${o.path}`;
    add(now, at);
    if (open.size) add(lost(now, open), `${at} [contents lost]`);
    for (const d of DISKS) add({ ...now, [d]: synced[d] }, `${at} [${d} as last synced]`);
    add({ ...synced, vendor: now.vendor }, `${at} [only /vendor newer]`);
  }
  return { ops, states: [...all.values()], end: now };
}
function lost(disks: Disks, open: ReadonlySet<string>): Disks {
  const cut = (tree: Tree): Tree => new Map([...tree].map(([p, t]) => [p, open.has(p) && t.kind === "file" ? { ...t, from: undefined } : t]));
  return { vendor: cut(disks.vendor), data: cut(disks.data), cache: cut(disks.cache) };
}

export function build(disks: Disks, root: string): void {
  for (const d of DISKS) {
    fs.rmSync(join(root, d), { recursive: true, force: true });
    if (!disks[d].size) fs.mkdirSync(join(root, d));
    for (const [path, t] of [...disks[d]].sort(([a], [b]) => (a < b ? -1 : 1))) {
      const real = join(root, path);
      fs.mkdirSync(dirname(real), { recursive: true });
      if (t.kind === "link") { fs.symlinkSync(t.to!, real); continue; }
      if (t.kind === "dir") fs.mkdirSync(real, { recursive: true });
      else if (t.from) fs.copyFileSync(t.from, real);
      else fs.writeFileSync(real, "");
      fs.chmodSync(real, t.mode);
    }
  }
}
