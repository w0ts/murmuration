// Builds what runs on the made-up goggles: node programs.mjs <source of 0.5.0> <source with the patches> <this folder> <out>
// The old source has its own list of files: hostbuild.old.mjs is its hostbuild.ts.
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { buildHostLink, buildHostTgd } from "../../../forks/tinkerglass/device/runtime/tgd/test/hostbuild.ts";

const [OLD, NEW, HERE, OUT] = process.argv.slice(2);
const old = await import(process.env.HOSTBUILD_OLD!) as { buildHostTgd: typeof buildHostTgd };
mkdirSync(OUT, { recursive: true });
old.buildHostTgd(OLD, join(OUT, "tgd.old"));
buildHostTgd(NEW, join(OUT, "tgd.new"));
buildHostLink(NEW, join(OUT, "link"));
execFileSync("strip", [join(OUT, "tgd.old"), join(OUT, "tgd.new")]);
execFileSync("cc", ["-shared", "-fPIC", "-O1", "-Wall", "-Wextra", "-o", join(OUT, "shim.so"), join(HERE, "shim.c"), "-ldl"], { stdio: "inherit" });
