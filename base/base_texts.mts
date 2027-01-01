// Mac: the licence texts and SOURCE.txt into the base's zip, beside what goes onto the goggles. Right after the base was built from this tree.
// base_texts.mts <base.zip> <whole package .zip>    SPDX-License-Identifier: AGPL-3.0-or-later
import { readFileSync, renameSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { unzipSync, zipSync } from "../forks/tinkerglass/node_modules/fflate/esm/index.mjs";
import { readBundle } from "../forks/tinkerglass/host/core/src/bundle.ts";
import { readWhole } from "../forks/tinkerglass/host/core/src/whole.ts";
import { BASE_SOURCE, baseTexts, sourceText, sumsNow } from "./texts.mts";

const [base, whole] = process.argv.slice(2);
if (!base || !whole) throw new Error("base_texts.mts <base.zip> <whole package .zip>");
const read = (file: string) => new Uint8Array(readFileSync(file)), tree = fileURLToPath(new URL("..", import.meta.url)).replace(/\/$/, "");
const { meta, files } = await readBundle(read(base), "local"), { bundle, texts } = await readWhole(read(whole));
const source = sourceText({ id: "base", version: meta.version, whole: bundle.meta.version, files: [...files.keys()], sums: sumsNow(tree) });
const zip = zipSync({ ...unzipSync(read(base)), ...baseTexts(texts), [BASE_SOURCE]: new TextEncoder().encode(source) }, { level: 9, mtime: new Date("2026-01-01T00:00:00Z") });
await readBundle(zip, "local"); // as the installer reads it
writeFileSync(`${base}.new`, zip);
renameSync(`${base}.new`, base);
