// node --import tsx --test texts.test.mts    from forks/tinkerglass, with the path of this file. SPDX-License-Identifier: AGPL-3.0-or-later
import assert from "node:assert/strict";
import test from "node:test";
import { gunzipSync } from "node:zlib";
import { baseTexts, isPublic, KEPT, lacking, moduleTexts, readSource, SOURCE, sumsOf, type Texts } from "./texts.mts";

const txt = (s: string) => new TextEncoder().encode(s), say = (d?: Uint8Array) => new TextDecoder().decode(d);
const PATHS = ["tinkerglass/LICENSE", "tinkerglass/NOTICE", "tinkerglass/contract/LICENSE-MIT", "services/LICENSE", "services/NOTICE", "services/core/NOTICE", "fpvos/LICENSE", "fpvos/NOTICE",
  "fpvos/LICENSES/GPL-3.0-only.txt", "listener/LICENSE", "listener/NOTICE", "home/LICENSE", "home/NOTICE", "rust-crates.txt", "rust-library/COPYRIGHT-library.html", "rust-library/MIT.txt"];
const WHOLE: Texts = Object.fromEntries(PATHS.map((p) => [`licences/${p}`, txt(p)]));
const SUMS = { "forks/fpvos": "a".repeat(64), "forks/tinkerglass": "b".repeat(64) };
const of = (id: string, files: string[] = [], isWholeBase = false, texts = WHOLE) => moduleTexts(texts, { id, version: "1.2.3", whole: "9.9.9", files, isWholeBase, sums: SUMS });

test("each module has its own texts, the notice of tinkerglass and its source", () => {
  for (const id of ["core", "home", "screencast", "pcdisplay", "fpvos", "listener"]) {
    const got = of(id);
    assert.deepEqual(lacking(id, got), []);
    assert.equal(say(got["licences/tinkerglass/NOTICE"]), "tinkerglass/NOTICE");
    assert.ok(got[`licences/${id}/SOURCE.txt`]);
  }
  assert.ok(of("fpvos")["licences/fpvos/LICENSES/GPL-3.0-only.txt"]);
  assert.deepEqual(Object.keys(of("pcdisplay")).sort(), ["licences/pcdisplay/LICENSE", "licences/pcdisplay/NOTICE", "licences/pcdisplay/SOURCE.txt", "licences/tinkerglass/NOTICE"]);
});
test("the Rust texts are in home alone, the two large ones packed", () => {
  const home = of("home");
  assert.equal(gunzipSync(home["licences/rust/rust-crates.txt.gz"]).toString(), "rust-crates.txt");
  assert.equal(gunzipSync(home["licences/rust/COPYRIGHT-library.html.gz"]).toString(), "rust-library/COPYRIGHT-library.html");
  assert.ok(home["licences/rust/MIT.txt"] && !home["licences/rust/rust-crates.txt"]);
  assert.ok(!Object.keys(of("screencast")).some((p) => p.startsWith("licences/rust/")));
  const { "licences/rust-crates.txt": _, ...less } = WHOLE;
  assert.deepEqual(lacking("home", of("home", [], false, less)), ["licences/rust/rust-crates.txt.gz"]);
  assert.ok(!home["licences/core/LICENSE"] && of("home", [], true)["licences/core/LICENSE"]);
});
test("without public source: not to be passed on", () => {
  const source = (id: string, files: string[] = []) => say(of(id, files)[`licences/${id}/SOURCE.txt`]);
  for (const id of ["listener", "open_ofdm", "a_new_one"]) assert.ok(source(id).startsWith(KEPT) && !source(id).includes("http"));
  assert.ok(source("fpvos").startsWith(SOURCE) && readSource(source("fpvos")).version === "9.9.9");
  assert.deepEqual(readSource(source("fpvos")).sums, SUMS);
  assert.match(source("analog"), /Sum of forks\/analog: not known/);
  assert.ok(isPublic("screencast", ["assets/share.json"]) && source("screencast", ["assets/feed.json"]).startsWith(KEPT));
});
test("a package with an exchanged part does not say of which source it is", () => {
  const texts = { "licences/source-sums.json": txt(JSON.stringify(SUMS)) };
  assert.deepEqual(sumsOf(texts, []), SUMS);
  assert.deepEqual(sumsOf(texts, ["analog"]), {});
  assert.deepEqual(sumsOf({}, []), {});
});
test("the base has tinkerglass's texts and those of our core", () => {
  assert.deepEqual(Object.keys(baseTexts(WHOLE)).sort(), ["licences/core/LICENSE", "licences/core/NOTICE", "licences/tinkerglass/LICENSE", "licences/tinkerglass/NOTICE", "licences/tinkerglass/contract/LICENSE-MIT"]);
  assert.throws(() => baseTexts({}), /licences\/tinkerglass\/LICENSE/);
});
