// Builds what runs on the made-up goggles: node programs.mjs <source of 0.5.0> <source with the patches> <this folder> <out>
// The old source has its own list of files: hostbuild.old.mjs is its hostbuild.ts.
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { buildHostLink, buildHostTgd } from "../../../forks/tinkerglass/device/runtime/tgd/test/hostbuild.ts";

const [OLD, NEW, HERE, OUT] = process.argv.slice(2);
const old = await import(process.env.HOSTBUILD_OLD!) as { buildHostTgd: typeof buildHostTgd };
mkdirSync(OUT, { recursive: true });
old.buildHostTgd(OLD, join(OUT, "tgd.old"));
buildHostTgd(NEW, join(OUT, "tgd.new"));
buildHostLink(NEW, join(OUT, "link"));
// the same two with labels that stay with a file: the host's stand-in for them keeps none. Only for mac.mts, from a copy of the sources
for (const [from, name, build] of [[OLD, "old", old.buildHostTgd], [NEW, "new", buildHostTgd]] as const) {
  const src = join(OUT, `src-${name}`), plat = join(src, "device/runtime/tgd/plat.c");
  for (const d of ["device", "contract", "host"]) cpSync(join(from, d), join(src, d), { recursive: true, filter: (p) => !/node_modules|\/out(\/|$)|\/target(\/|$)/.test(p.slice(from.length)) });
  const text = readFileSync(plat, "utf8"), set = "    (void)path; (void)label;\n    return 0;", get = "    (void)path; (void)out; (void)n;\n    return -1;";
  if (text.split(set).length !== 2 || text.split(get).length !== 2) throw new Error("plat.c: its stand-ins for the labels look different");
  writeFileSync(plat, `${text.replace("int plat_self_context(char *out, size_t n) { snprintf(out, (size_t)n, \"host\")", (l) => `#include <sys/xattr.h>\n${l}`).replace(set, '    (void)lsetxattr(path, "user.label", label, strlen(label) + 1, 0);\n    return 0;').replace(get, '    ssize_t r = lgetxattr(path, "user.label", out, n - 1);\n    if (r <= 0) return -1;\n    out[r] = 0;\n    return 0;')}`);
  build(src, join(OUT, `tgd.${name}.labels`)); execFileSync("strip", [join(OUT, `tgd.${name}.labels`)]); rmSync(src, { recursive: true });
}
execFileSync("strip", [join(OUT, "tgd.old"), join(OUT, "tgd.new")]);
execFileSync("cc", ["-shared", "-fPIC", "-O1", "-Wall", "-Wextra", "-o", join(OUT, "shim.so"), join(HERE, "shim.c"), "-ldl"], { stdio: "inherit" });
