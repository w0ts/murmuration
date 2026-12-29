// PC display's program and its service: only a pair that fits is packed or installed.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { checkTogether, pairFault } from "../src/together.ts";

const bytes = (s: string) => new TextEncoder().encode(s);
const NEW = "\0tg-pcdisplay-pair=1\0", OTHER = "\0tg-pcdisplay-pair=2\0", OLD = "no number";

/** `service`: whether the services have PC display */
const files = (bridge: string | null, services: string | null, service: boolean) => new Map([
  ...(bridge === null ? [] : [["mods/pcdisplay/bin/pcdisplay_bridge", bytes(bridge)] as const]),
  ...(services === null ? [] : [["mods/screencast/bin/tinkerglass_plugins", bytes(services)] as const]),
  ...(service ? [["mods/screencast/assets/pcdisplay.json", bytes("{}")] as const] : []),
]);

test("the pairs that may be there together", () => {
  for (const [what, set] of Object.entries({
    "neither": files(null, OLD, false),
    "both of one version": files(NEW, NEW, true),
    "a program from before the rule, no service: as installed until now": files(OLD, OLD, false),
  })) assert.equal(pairFault(set), null, what);
});

test("a pair that does not fit is refused, with what to do", () => {
  const cases: [ReturnType<typeof files>, RegExp][] = [
    [files(NEW, OLD, false), /without its service.*PCDISPLAY=1/], [files(NEW, null, false), /without its service/],
    [files(null, NEW, true), /without its program/], [files(OLD, NEW, true), /not from the same version/],
    [files(NEW, OLD, true), /not from the same version/], [files(OTHER, NEW, true), /pair=2.*pair=1.*not from the same version/]];
  for (const [set, why] of cases) assert.throws(() => checkTogether(set), why);
});

test("the program and the service have the same number in their sources", () => {
  const root = new URL("../../../", import.meta.url);
  const number = (file: string) => /"(tg-pcdisplay-pair=\d+)"/.exec(readFileSync(new URL(file, root), "utf8"))?.[1];
  const program = number("mods/pcdisplay/bridge/owner.h");
  assert.ok(program);
  assert.equal(number("../../os/plugins/pcdisplay/src/lib.rs"), program);
});
