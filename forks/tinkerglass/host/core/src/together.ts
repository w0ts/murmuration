// PC display's program and its service: the program shows a picture only when the service lets it, because only the service
// knows about aircraft. A pair that does not fit is neither packed nor installed.
import type { Bundle } from "./bundle.ts";

const BRIDGE = "mods/pcdisplay/bin/pcdisplay_bridge";
const SERVICES = "mods/screencast/bin/tinkerglass_plugins";
const SERVICE = "mods/screencast/assets/pcdisplay.json";
/** OWNER_PAIR in mods/pcdisplay/bridge/owner.h, PAIR in os/plugins/pcdisplay/src/lib.rs */
const PAIR = /tg-pcdisplay-pair=\d+/;

const pairOf = (program: Uint8Array | undefined) => (program ? PAIR.exec(new TextDecoder("latin1").decode(program))?.[0] ?? null : null);

/** Why the two may not be on the goggles together, or null. Programs from before the rule have no number: such a program
 *  without the service is what was installed until then, and stays possible. */
export function pairFault(files: Bundle["files"]): string | null {
  const bridge = files.get(BRIDGE), served = files.has(SERVICE);
  if (!bridge) return served ? "PC display's service is there without its program" : null;
  const its = pairOf(bridge), services = served ? pairOf(files.get(SERVICES)) : null;
  if (!its && !served) return null;
  if (!served) return "PC display's program is there without its service: build the services with PCDISPLAY=1";
  return its && its === services ? null : `PC display's program (${its ?? "no number"}) and its service (${services ?? "no number"}) are not from the same version: build both anew`;
}

/** Both or none, and for each other. */
export function checkTogether(files: Bundle["files"]): void {
  const fault = pairFault(files);
  if (fault) throw new Error(fault);
}
