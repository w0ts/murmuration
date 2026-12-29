// Icons in runs, in a bundle: only they change, and the lists name what is there.
import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex, type Bundle, type FileEntry } from "../src/bundle.ts";
import { packIcon, packIcons } from "../src/icon.ts";

test("a bundle keeps its other files, and its lists get the new sizes and sums", async () => {
  const icon = new Uint8Array(12 + 64 * 4);
  icon.set(new TextEncoder().encode("NC01"));
  icon[4] = icon[8] = 8;
  const text = new TextEncoder().encode("as it was"), files = new Map([["core/i.rgba", icon], ["mods/a/i.rgba", icon], ["mods/a/a.so", text]]);
  const entry = async (path: string): Promise<FileEntry> => ({ path, size: files.get(path)!.length, sha256: await sha256Hex(files.get(path)!), kind: "file" }) as unknown as FileEntry;
  const before = { source: "local", files, meta: { version: "1", runtime: { files: [await entry("core/i.rgba")] },
    mods: [{ manifest: { id: "a" }, files: [await entry("mods/a/i.rgba"), await entry("mods/a/a.so")] }] } } as unknown as Bundle;
  const after = await packIcons(before);
  assert.equal(before.files.get("core/i.rgba"), icon, "the one given stays");
  assert.equal(after.files.get("mods/a/a.so"), text);
  assert.deepEqual(after.meta.mods[0].files[1], before.meta.mods[0].files[1]);
  for (const f of [...after.meta.runtime.files, after.meta.mods[0].files[0]]) {
    const data = after.files.get(f.path)!;
    assert.deepEqual(data, packIcon(icon));
    assert.deepEqual([f.size, f.sha256], [data.length, await sha256Hex(data)]);
  }
});
