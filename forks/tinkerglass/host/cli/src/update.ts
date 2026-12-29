// `tg update <file>`: the one package onto the goggles. Without --confirm it only shows what would happen.
import { readFileSync } from "node:fs";
import { Option } from "commander";
import { backendOf, requirePart } from "../../core/src/backend.ts";
import { planUpdate, sameAsPlanned, updateText } from "../../core/src/update.ts";
import { readWhole } from "../../core/src/whole.ts";
import { serviceChannel, withGoggles } from "./commands.ts";
import { act, deviceOptions, program, type DeviceOpts, type Run } from "./registry.ts";

interface UpdateOpts extends DeviceOpts { temporary?: boolean; confirm?: string }

async function updateCmd(r: Run<UpdateOpts>): Promise<number> {
  const { opts, args: [file], out } = r, temporary = !!opts.temporary;
  if (opts.confirm !== undefined && !/^[0-9a-f]{64}$/.test(opts.confirm)) throw new Error("--confirm needs the whole number from the preview");
  const whole = await readWhole(new Uint8Array(readFileSync(file)));
  return withGoggles(r, async ({ g, firmware: fwOf, o }) => {
    const fw = fwOf(await g.status());
    if (temporary) requirePart(fw, "ram", "a temporary install");
    const p = await planUpdate(g, whole, fw, temporary);
    if (opts.confirm === undefined) {
      const { plan, bundle: _files, ...said } = p;
      out(["Preview, nothing was changed.", ...updateText(p), `To do exactly this: the same command with --confirm=${p.confirm}`].join("\n"),
        { ok: true, preview: true, version: plan.version, dir: plan.dir, ...said });
      return 0;
    }
    if (opts.confirm !== p.confirm) throw new Error("this is not what the preview showed: nothing was installed, look at the preview again");
    let live = g;
    const base = o(out);
    const result = await backendOf(fw).install(g, p.bundle, { mods: p.plan.mods.filter((m) => !m.manifest.id.startsWith("core.")).map((m) => m.manifest.id), bootStart: p.bootStart }, {
      ...base, firmware: fw, service: serviceChannel(r, fw), target: temporary ? "ram" : "vendor", client: `tg update ${p.plan.version}`,
      preflight: () => sameAsPlanned(live, whole, fw, p),
      usbSwitch: !temporary,
      reconnected: (n) => { live = n; base.reconnected?.(n); },
    });
    out(result.ok ? `${result.plan.dir} ${temporary ? "runs from memory" : "is installed"} and healthy` : `failed: ${result.error}${result.rolledBack ? " (back on the version before)" : ""}`,
      { ok: result.ok, dir: result.plan.dir, rolledBack: result.rolledBack, error: result.error, suspect: result.suspect });
    return result.ok ? 0 : 1;
  });
}

deviceOptions(program.command("update").description("put the one package on the goggles: everything in it, and nothing else. Shows what would change; does it only with --confirm"))
  .argument("<file>", "the file tg dev pack-all made")
  .option("--temporary", "only into memory, gone when the goggles are switched off")
  .addOption(new Option("--confirm <number>", "do exactly what the preview with this number showed"))
  .action(act<UpdateOpts>(updateCmd));
