// Run: pnpm test (or tsx --test mods/analog/test/notices.test.ts)
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const DIR = resolve(dirname(fileURLToPath(import.meta.url)));

test("the notices go along onto the goggles", () => {
  const text = (name: string) => readFileSync(join(DIR, "..", name), "utf8");
  assert.equal(text("assets/NOTICE"), text("NOTICE") + text("THIRD-PARTY-NOTICES"));
  assert.ok(JSON.parse(text("mod.json")).assets.includes("assets/NOTICE"));
});
