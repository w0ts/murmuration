// Where a mod's files are (tgc_installed): in the folder of its module on /data while that runs (run/modules, written by tgd), else in the version.
// SPDX-License-Identifier: AGPL-3.0-or-later
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { linuxC } from "../../../../host/testing.ts";
import { tmpDir } from "../../../../host/leftovers.ts";

const { before, after, test } = linuxC;
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../../../.."), tmp = tmpDir("installed-"), driver = join(tmp, "installed");
const RUN = join(tmp, "data/tinkerglass/run"), V = "/vendor/tinkerglass/current", M = "/data/tinkerglass/modules";
before(() => {
  mkdirSync(RUN, { recursive: true });
  execFileSync("cc", ["-DTG_HOST", "-O1", "-Wall", "-Wextra", "-Werror", "-Wno-format-truncation", "-std=gnu11", "-I", join(root, "device/sdk"),
    "-I", join(root, "device/runtime/common"), "-o", driver, join(root, "device/runtime/common/test/installed.c"), join(root, "device/runtime/common/tgc.c")]);
});
after(() => rmSync(tmp, { recursive: true, force: true }));
const where = (...rel: string[]) => execFileSync(driver, rel, { encoding: "utf8", env: { ...process.env, TG_ROOT: tmp, TG_CURRENT_DIR: "" } }).trim().split("\n");

test("no report, or the base alone: the version's", () => {
  assert.deepEqual(where("mods/home", "mods/home/bin/home", "menu"), [`${V}/mods/home`, `${V}/mods/home/bin/home`, `${V}/menu`]);
  writeFileSync(join(RUN, "modules"), "tinkerglass-modules 1\nran alone\n");
  assert.deepEqual(where("mods/home"), [`${V}/mods/home`]);
});

test("one that runs: its folder on /data; one left out, one with a name that only begins alike, another file: the version's", () => {
  writeFileSync(join(RUN, "modules"), `tinkerglass-modules 1\nran set\nmodule homes v3-c runs\nmodule home v1.0.0-ab runs\nmodule rx v2-b needs home 3\nmodule ry v2-b missing\nmodule rz ../x runs\n`);
  assert.deepEqual(where("mods/home", "mods/home/bin/home", "mods/hom", "mods/rx/a", "mods/ry", "mods/rz", "core/home"), [
    `${M}/home/v1.0.0-ab`, `${M}/home/v1.0.0-ab/bin/home`, `${V}/mods/hom`, `${V}/mods/rx/a`, `${V}/mods/ry`, `${V}/mods/rz`, `${V}/core/home`]);
});

test("the module core: a file that it has stands for the version's core/, another one is the version's", () => {
  writeFileSync(join(RUN, "modules"), "tinkerglass-modules 1\nran set\nmodule core v1-ab runs\n");
  mkdirSync(join(tmp, M, "core/v1-ab/bin"), { recursive: true });
  writeFileSync(join(tmp, M, "core/v1-ab/bin/x"), "");
  assert.deepEqual(where("core/bin/x", "core/bin/y", "corex/a", "core"), [`${M}/core/v1-ab/bin/x`, `${V}/core/bin/y`, `${V}/corex/a`, `${V}/core`]);
  writeFileSync(join(RUN, "modules"), "tinkerglass-modules 1\nran set\nmodule core v1-ab missing\n");
  assert.deepEqual(where("core/bin/x"), [`${V}/core/bin/x`]);
});

test("tg_module.h, for programs without the runtime's code, says the same", () => {
  const same = () => { for (const [mod, file] of [["home", "bin/home"], ["rx", "a"], ["ry", "b/c"], ["rz", "d"]]) assert.deepEqual(where("--module", RUN, mod, file), where(`mods/${mod}/${file}`)); };
  writeFileSync(join(RUN, "modules"), "tinkerglass-modules 1\nran set\nmodule homes v3-c runs\nmodule home v1.0.0-ab runs\nmodule rx v2-b needs home 3\nmodule ry v2-b runs\nmodule rz ../x runs\n");
  same();
  rmSync(join(RUN, "modules"));
  same();
});
