// Do the defaults of mod.json reach cfg_get when nothing was ever set? With the settings as the module has them (base/modules.mts) and as
// tgd joins them for all readers (run/modules.settings), read by the loader's own code. From forks/tinkerglass: tsx <this>
// SPDX-License-Identifier: AGPL-3.0-or-later
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { BundleMod } from "../../../forks/tinkerglass/host/core/src/bundle.ts";
import { validateManifest } from "../../../forks/tinkerglass/host/core/src/mod/manifest.ts";
import { settingsText } from "../../../forks/tinkerglass/host/core/src/plan.ts";

const here = dirname(fileURLToPath(import.meta.url)), device = resolve(here, "../../../forks/tinkerglass/device");
const manifest = validateManifest(JSON.parse(readFileSync(join(here, "../mod.json"), "utf8")));
const root = mkdtempSync(join(tmpdir(), "update-blocker-")), data = join(root, "data/tinkerglass");
try {
  const program = join(root, "default_test"), mac = process.platform === "darwin" ? ["-Dst_mtim=st_mtimespec", "-D_DARWIN_C_SOURCE"] : [];
  execFileSync("cc", ["-DTG_HOST", ...mac, "-Wall", "-Wextra", "-Wno-format-truncation", "-std=gnu11", "-I", join(here, "../src"), "-I", join(device, "sdk"),
    "-I", join(device, "runtime/common"), "-o", program, join(here, "default_test.c"), join(device, "runtime/common/tgc.c")]);
  const said = () => execFileSync(program, { encoding: "utf8", env: { ...process.env, TG_ROOT: root } }).trim().split("\n");
  for (const folder of ["run", "config"]) mkdirSync(join(data, folder), { recursive: true });
  const joined = join(data, "run/modules.settings"), kept = join(data, "config/tfourj_update_blocker.conf");
  writeFileSync(joined, settingsText([{ manifest, files: [] } as unknown as BundleMod]));
  assert.deepEqual(said(), ["block 1 1", "blocks 1", "spoof 1 1", "version 5 Stock"], "never set");
  writeFileSync(kept, "version=Older\n");
  assert.deepEqual(said(), ["block 1 1", "blocks 1", "spoof 1 1", "version 5 Stock"], "another one set, and a choice that is none");
  writeFileSync(kept, "block=0\nversion=Latest\n");
  assert.deepEqual(said(), ["block 1 0", "blocks 0", "spoof 1 1", "version 6 Latest"], "the user's own");
  unlinkSync(kept);
  unlinkSync(joined);
  assert.deepEqual(said().slice(0, 2), ["block -1 ", "blocks 1"], "the settings are not there");
  console.log("ok");
} finally { rmSync(root, { recursive: true, force: true }); }
