// `tg update`: one file is the whole, so what is installed and not in it goes. First a look at what would happen, with a
// number for exactly that; then the same again with the number. The writing itself is install.ts and tgd, as ever.
import { sha256Hex } from "./bundle.ts";
import type { LinkGoggles } from "./goggles.ts";
import { readInstalledMods, type InstalledMods } from "./mod/installed.ts";
import { fitsRamInstall, makePlan, type Plan } from "./plan.ts";
import { isHealthy, type TgdStatus } from "./tgd.ts";
import { hasCutFixes, partsOf, wholeForTry, type Whole } from "./whole.ts";

export interface PartChange {
  id: string;
  name: string;
  action: "add" | "update" | "keep" | "remove";
  from: string | null;
  to: string | null;
}

export interface UpdatePlan {
  name: string;
  plan: Plan;
  bundle: Whole["bundle"];
  changes: PartChange[];
  temporary: boolean;
  bootStart: boolean;
  /** one version is kept to go back to: the running one. The others go */
  back: string | null;
  dropped: string[];
  leftOut: string[];
  notes: string[];
  confirm: string;
}

const CUT_FIXES_MISSING =
  "this file's tgd lacks the fixes for a power cut during an update (tgd-1-cuts.patch): nothing is installed for good with it";

const installedName = (mod: InstalledMods["mods"][number]): string =>
  mod.release?.manifest.name ?? mod.local?.meta.manifest.name ?? mod.id;

/** Same files and rights? Their own lists tell, without reading the files. */
function sameFiles(plan: Plan, mod: InstalledMods["mods"][number]): boolean {
  const old = mod.local?.meta.files ?? mod.release?.files;
  if (!old) return false;
  const now = plan.mods.find((m) => m.manifest.id === mod.id)?.files.filter((f) => old.some((o) => o.path === f.path));
  return now?.length === old.length && old.every((o) => now.some((f) => f.path === o.path && f.sha256 === o.sha256 && f.mode === o.mode));
}

function changesOf(plan: Plan, bundle: Whole["bundle"], installed: InstalledMods | null): PartChange[] {
  const before = new Map((installed?.mods ?? []).map((m) => [m.id, m]));
  const parts = partsOf(bundle).map(({ manifest: m }): PartChange => {
    const old = before.get(m.id);
    return { id: m.id, name: m.name, action: !old ? "add" : old.version === m.version && sameFiles(plan, old) ? "keep" : "update",
      from: old?.version ?? null, to: m.version };
  });
  const stays = new Set(parts.map((p) => p.id));
  const gone = [...before.values()].filter((m) => !stays.has(m.id))
    .map((m): PartChange => ({ id: m.id, name: installedName(m), action: "remove", from: m.version, to: null }));
  return [...gone, ...parts];
}

function notesOf(whole: Whole, status: TgdStatus | null, temporary: boolean, bootStart: boolean, plan: Plan): string[] {
  const notes = [...plan.warnings];
  if (!temporary && whole.meta.exchanged.length)
    notes.push(`parts were exchanged in this file (${whole.meta.exchanged.join(", ")}): it was not tested as a whole, and it takes the place of the version before`);
  if (temporary && !hasCutFixes(whole.bundle)) notes.push("only for a try: this file cannot be installed for good (its tgd lacks the power cut fixes)");
  if (!temporary && status?.installed && !isHealthy(status)) notes.push("what is installed does not run now: whether it can be gone back to is not sure");
  if (!temporary && status?.installed && !bootStart) notes.push("start at power-on is off and stays off");
  return notes;
}

/** What `tg update` would do. Reads only. */
export async function planUpdate(g: LinkGoggles, whole: Whole, firmware: { version: string | null; platform: string }, temporary: boolean): Promise<UpdatePlan> {
  if (!temporary && !hasCutFixes(whole.bundle)) throw new Error(CUT_FIXES_MISSING);
  const status = await g.status();
  const installed = await readInstalledMods(g);
  if (installed?.ram && !temporary) throw new Error("a try from memory is running: switch the goggles off and on first");
  const bundle = temporary ? await wholeForTry(whole) : whole.bundle;
  const plan = await makePlan(bundle, { mods: partsOf(bundle).map((m) => m.manifest.id), bootStart: false }, firmware.version, firmware.platform);
  if (temporary && !fitsRamInstall(plan)) {
    const size = plan.files.reduce((sum, f) => sum + f.data.length, 0);
    throw new Error(`too big for a try from memory (${size} bytes)`);
  }
  const bootStart = !temporary && !!status?.armed;
  const changes = changesOf(plan, bundle, installed);
  const back = installed && !installed.ram && !temporary ? installed.dir : null;
  const dropped = temporary ? [] : (status?.other_versions ?? []).filter((dir) => dir !== plan.dir);
  const confirm = await sha256Hex(new TextEncoder().encode(JSON.stringify(
    { installed, dropped, index: plan.index, changes, firmware, bootStart, temporary })));
  return { name: whole.meta.name, plan, bundle, changes, temporary, bootStart, back, dropped,
    leftOut: temporary ? whole.meta.try_without : [], notes: notesOf(whole, status, temporary, bootStart, plan), confirm };
}

const size = (plan: Plan) => `${(plan.files.reduce((sum, f) => sum + f.data.length, 0) / 1e6).toFixed(1)} MB, ${plan.files.length} files`;

/** The preview for a person. Every part that goes has a line of its own, first. */
export function updateText(p: UpdatePlan): string[] {
  const label = (c: PartChange) => `${c.name}${c.name.toLowerCase() === c.id ? "" : ` (${c.id})`}`;
  const of = (action: PartChange["action"], line: (c: PartChange) => string) => p.changes.filter((c) => c.action === action).map(line);
  return [
    `${p.name} ${p.plan.version}, ${p.plan.dir}: ${size(p.plan)}${p.temporary ? ", only in memory until the goggles are switched off" : ""}`,
    ...of("remove", (c) => `  GOES     ${label(c)} ${c.from}`),
    ...of("add", (c) => `  new      ${label(c)} ${c.to}`),
    ...of("update", (c) => `  changes  ${label(c)} ${c.from === c.to ? `${c.to}, other files` : `${c.from} -> ${c.to}`}`),
    ...of("keep", (c) => `  same     ${label(c)} ${c.to}`),
    ...(p.temporary ? [] : [`  to go back to: ${p.back ?? "nothing, no version is installed"}`]),
    ...p.dropped.map((dir) => `  GOES     the older version ${dir}, once the new one runs well`),
    ...(p.leftOut.length ? [`  left out of the try: ${p.leftOut.length} files (${p.leftOut.join(" ")})`] : []),
    ...(p.temporary ? [] : [`  start at power-on: ${p.bootStart ? "stays on" : "off"}`]),
    ...p.notes.map((note) => `  note: ${note}`),
  ];
}

/** Just before the first write: is it still what the person said yes to? */
export async function sameAsPlanned(g: LinkGoggles, whole: Whole, firmware: { version: string | null; platform: string }, planned: UpdatePlan): Promise<void> {
  const now = await planUpdate(g, whole, firmware, planned.temporary);
  if (now.confirm !== planned.confirm) throw new Error("the goggles changed since the preview: nothing was installed, look at the preview again");
}
