// Everything into one file, index.html: nothing is loaded from anywhere. SPDX-License-Identifier: AGPL-3.0-or-later
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";

const here = new URL("../", import.meta.url), at = (name) => new URL(name, here);
const text = (name) => readFileSync(at(name), "utf8"), base64 = (name) => readFileSync(at(name)).toString("base64");
const HOME = "tree/mods/home", KIT = "tree/forks/tinkerglass/device/lib/ui/font", SITE = "tree/os/plugins/airdrop/src";

/** The page's own programs, with what a browser's address would tell them given by the demo. A change there that this misses is an error */
function changed(name, changes) {
  return changes.reduce((all, [old, now]) => {
    if (!all.includes(old)) throw new Error(`${name}: not found: ${old}`);
    return all.replaceAll(old, now);
  }, text(name));
}

/** What the demo changes in the page's programs. The others are as they are, new ones too */
const CHANGED = {
  "home.js": [["location.pathname", "demo.path"], ["location.hostname", "demo.host"], ["`/small/${one.picture}`", "demo.small(one.picture)"], ['import("/private.js")', "import(demo.filter)"]],
  "play.js": [["`/play/${file}`", "demo.film(file)"]],
  // the space bar is OK, too
  "screen.js": [['Enter: "ok", Escape', 'Enter: "ok", " ": "ok", Escape']],
};
const programs = Object.fromEntries(readdirSync(at(SITE)).filter((n) => n.endsWith(".js")).map((n) => [`/${n}`, changed(`${SITE}/${n}`, CHANGED[n] ?? [])]));
for (const [, name] of text(`${SITE}/page.rs`).matchAll(/_PROGRAM: &str = "([^"]+)"/g)) if (!programs[name]) throw new Error(`page.rs: the program ${name} is not in ${SITE}`);
const pages = text("web/js/site.js").match(/^const PAGES = \{(.*?)\}/m)[1], leftOut = text("web/js/site.js").match(/^const LEFT_OUT = \[(.*?)\]/m)[1];
for (const [, to] of text(`${SITE}/tabs.html`).matchAll(/href="(\/[^"]*)"/g)) if (!pages.includes(`"${to}":`) && !leftOut.includes(`"${to}"`)) throw new Error(`tabs.html: a new tab, ${to}. web/js/site.js (PAGES) and web/rust/src/lib.rs (site_page) do not know it`);

/** Home's own settings as its manifest has them: the simulator's list may be older. In the lines that core.settings gives (rust/home/src/parts) */
function settingsOf({ config }) {
  // DJI's own sounds are not ours to give; and without the pictures, which are not in here
  const NOT_HERE = { sound: ["Original"], background: ["Aurora", "Stars", "My picture"] };
  return Object.entries(config).flatMap(([key, s]) => {
    const has = { bool: "", enum: `\t${(s.options ?? []).filter((o) => !NOT_HERE[key]?.includes(o)).join("|")}`, int: `\t${[s.min, s.max, s.step, s.unit].join("|")}` }[s.type];
    if (has === undefined) throw new Error(`mod.json: ${key} is of a new kind, ${s.type}`);
    if (s.type === "enum" && !has.slice(1).split("|").includes(s.default)) throw new Error(`mod.json: ${key} is ${s.default}, which the demo does not have`);
    const now = s.type === "bool" ? Number(s.default) : s.default;
    return [`${s.type}\thome\t${key}\t${now}\t${s.label}${has}`, ...(s.live ? [`live\thome\t${key}`] : []),
      ...Object.entries(s.when ?? {}).map(([other, values]) => `when\thome\t${key}\t${other}\t${[values].flat().map((v) => (typeof v === "boolean" ? Number(v) : v)).join("|")}`), ...(s.help ? [`help\thome\t${key}\t${s.help}`] : [])];
  });
}
function installedSettings() {
  const lines = text(`${HOME}/sim/installed/settings`).split("\n"), from = lines.findIndex((l) => l.startsWith("mod\thome\t"));
  const to = lines.findIndex((l) => l.startsWith("open\thome\t"));
  if (from < 0 || to < from) throw new Error("sim/installed/settings: Home's part was not found");
  const other = lines.slice(from + 1, to).find((l) => !/^(bool|enum|int|live|help|when)\thome\t/.test(l));
  if (other) throw new Error(`sim/installed/settings: a new kind of line in Home's part: ${other}`);
  return [...lines.slice(0, from + 1), ...settingsOf(JSON.parse(text(`${HOME}/mod.json`))), ...lines.slice(to)].join("\n");
}
const version = text("out/version").trim();
const index = text(`${HOME}/sim/installed/index`);
if (!/^version .+$/m.test(index)) throw new Error("sim/installed/index: no version");

const packed = {
  version,
  clips: JSON.parse(text("web/clips.json")),
  // packed: the page would be a third bigger
  wasm: gzipSync(readFileSync(at("out/home.wasm")), { level: 9 }).toString("base64"),
  fonts: Object.fromEntries(["body", "mono", "small", "strong", "title"].map((n) => [`${n}.tgf`, base64(`${KIT}/${n}.tgf`)])),
  installed: { index: index.replace(/^version .+$/m, () => `version ${version}`), menu: text(`${HOME}/sim/installed/menu`), settings: installedSettings() },
  services: JSON.parse(text(`${HOME}/sim/services.json`)),
  site: {
    programs,
    letters: { "/regular.woff2": base64(`${SITE}/regular.woff2`), "/bold.woff2": base64(`${SITE}/bold.woff2`) },
  },
};
const licences = [`${text("out/version.txt")}\n${text("web/LICENCES.txt")}`, text(`${HOME}/NOTICE`), text("tree/os/plugins/airdrop/NOTICE"), text(`${KIT}/OFL.txt`), text("web/PARTS.txt"), text(`${HOME}/LICENSE`)].join(`\n\n${"-".repeat(72)}\n\n`);
const escaped = (t) => t.replaceAll("&", "&amp;").replaceAll("<", "&lt;");
const inScript = (t) => t.replaceAll("</script", "<\\/script").replaceAll("<!--", "<\\!--");
const scripts = [text("out/home.js"), `const PACKED = ${JSON.stringify(packed)};`, ...["core", "world", "film", "programs", "sound", "site", "main"].map((n) => text(`web/js/${n}.js`))].map(inScript).join("\n");
const font = (n) => `data:font/woff2;base64,${packed.site.letters[`/${n}.woff2`]}`;
// Home's own colours, those of this version
const look = text("tree/rust/home/src/theme.rs");
const colour = (name) => {
  const value = new RegExp(`^pub const ${name.toUpperCase()}: u32 = 0xff([0-9a-f_]{7});$`, "m").exec(look)?.[1];
  if (!value) throw new Error(`theme.rs: no colour ${name}`);
  return `--${name}:#${value.replace("_", "")}`;
};
const page = [["@colours@", ["back", "tile", "lit", "edge", "text", "dim", "accent"].map(colour).join(";")], ["@regular@", font("regular")], ["@bold@", font("bold")], ["@licences@", escaped(licences)], ["@programs@", scripts]]
  .reduce((all, [name, what]) => all.replace(name, () => what), text("web/page.html"));

writeFileSync(at("out/index.html"), page);
process.stdout.write(`out/index.html ${page.length} bytes, gzip ${gzipSync(page, { level: 9 }).length}\n`);
