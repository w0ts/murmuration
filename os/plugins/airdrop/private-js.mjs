// Makes src/private.js, the filter for the web page's saved logs, from tinkerglass's own: node private-js.mjs [--check]
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";

const top = new URL("../../../forks/tinkerglass/", import.meta.url);
const ts = createRequire(new URL("package.json", top))("typescript");
const from = readFileSync(new URL("host/core/src/private-lines.ts", top), "utf8");
if (/^import /m.test(from)) throw new Error("the filter imports something: the page has only this file");
const options = { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ES2022, removeComments: true };
const made = "// Made by private-js.mjs from forks/tinkerglass/host/core/src/private-lines.ts. Change it there\n" + ts.transpileModule(from, { compilerOptions: options }).outputText;
const to = new URL("src/private.js", import.meta.url);
if (!process.argv.includes("--check")) writeFileSync(to, made);
else if (readFileSync(to, "utf8") !== made) throw new Error("src/private.js is older than the filter: node private-js.mjs");
