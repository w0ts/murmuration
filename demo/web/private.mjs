// Whether something of this computer or its user is in the page: private.mjs FILE. Says of what kind, never what. SPDX-License-Identifier: AGPL-3.0-or-later
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { gunzipSync } from "node:zlib";

// the licence texts of others name their authors
const PARTS = readFileSync(new URL("PARTS.txt", import.meta.url), "utf8").replaceAll("&", "&amp;").replaceAll("<", "&lt;");
const file = new URL(`../${process.argv[2]}`, import.meta.url), html = readFileSync(file, "utf8").replace(PARTS, "");
const packed = JSON.parse(html.match(/^const PACKED = (.*);$/m)[1].replaceAll("<\\/script", "</script").replaceAll("<\\!--", "<!--"));
// the licence texts of others name their authors
const wasm = gunzipSync(Buffer.from(packed.wasm, "base64")).toString("latin1").replaceAll(/\nCopyright \(C\)[^\n]*/g, "");
const texts = { page: html.replaceAll(/[A-Za-z0-9+/=]{400,}/g, ""), "home.wasm": wasm };
const ask = (what, ...how) => { try { return execFileSync(what, how, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).split("\n").map((l) => l.trim()).filter(Boolean); } catch { return []; } };
const words = (all) => all.flatMap((line) => [line, ...line.split(/[\s.]+/)]);
const KINDS = {
  "a folder of a user": [/\/Users\/\w+/, /\/Volumes\/\w+/, homedir()],
  "an address in a home network": [/\b192\.168\.\d+\.\d+/, /\b10\.\d+\.\d+\.\d+\b/],
  "a device's address": [/\b[0-9a-f]{2}(:[0-9a-f]{2}){5}\b/i],
  "a mail address": [/[\w.+-]+@[\w-]+\.(com|net|org|ch|de|fr|io|me|dev)\b/i],
  "the user's name": words([...ask("id", "-F"), ...ask("git", "config", "--global", "user.name"), ...ask("id", "-un")]),
  "this computer's name": ["ComputerName", "LocalHostName", "HostName"].flatMap((n) => ask("scutil", "--get", n)),
  "a Wi-Fi name": ask("networksetup", "-listpreferredwirelessnetworks", "en0").slice(1),
};
const isIn = (text, one) => one instanceof RegExp ? one.test(text) : one.length > 3 && new RegExp(`(?<![\\w])${one.replace(/[^\w ]/g, "\\$&")}(?![\\w])`, "i").test(text);
const found = Object.entries(KINDS).flatMap(([kind, all]) => Object.entries(texts).filter(([, text]) => all.some((one) => isIn(text, one))).map(([name]) => `${name}: ${kind}`));
process.stdout.write(`private data: ${found.join(", ") || "none"} (${Object.entries(KINDS).map(([kind, all]) => `${kind} ${all.length}`).join(", ")})\n`);
process.exit(found.length ? 1 : 0);
