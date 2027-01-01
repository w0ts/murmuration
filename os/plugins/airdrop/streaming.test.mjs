// The page "Streaming" in a real browser without a window, on goggles that are made up: node --test os/plugins/airdrop/streaming.test.mjs
// CHROME: where it is
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";

const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const file = (name) => readFileSync(new URL(`src/${name}`, import.meta.url), "utf8");
const page = `${file("head.html")}<main><div id="streaming" data-token="1"></div>${["icons", "share", "streaming"].map((n) => `<script src="/${n}.js"></script>`).join("")}</main></body></html>`;
const NOTE = "Same Wi-Fi as the TV";
const OPEN = "No password: open to this Wi-Fi, GPS included";

/** What the web server and Home answer to somebody who is known, or to a guest of a trusted network: also after a change with the password. */
function answer(asked, isKnown, hasPassword) {
  if (asked === "streams") {
    const why = isKnown ? "" : "Password needed";
    const view = { id: "view", mode: "With password", name: "Goggles view", why, state: why, watch: "/watch/goggles-view", file: "/live.mp4", link: "", viewers: 1, wide: 0, high: 0, pictures: 0, bytes: 0 };
    return { streams: [view], may_end: isKnown, password: hasPassword, viewers: [{ n: 5, kind: "Browser", ...(isKnown && { from: "192.0.2.7" }), picture: "Goggles view", seconds: 3 }] };
  }
  const den = { id: 60, label: "Den", value: "Mac", press: "Select", ...(!isKnown && { sure: 1 }) };
  const forget = { id: 61, label: "Forget paired devices", value: "1", press: "Select", ask: "Cannot be undone", ...(!isKnown && { sure: 1 }) };
  const access = { id: 10, label: "Goggles view", value: "With password", turn: 1, choices: ["Off", "With password"] };
  const before = { id: 11, label: "PC, TV as before", value: "On", turn: 1 }, fresh = { id: 62, label: "New link", value: "", press: "Create" };
  const watches = { id: 1007, label: "Browser", value: "3 min", state: "Goggles view", press: "End" };
  const remote = { id: 10, label: "Auto-start", value: "Off", turn: 1, ask: "Connection may close", ...(!isKnown && { sure: 1, once: 1 }) };
  const web = { id: 1, label: "Web page", value: "http://goggles-made-up.local", turn: 1, help: "Recordings, screen", state: OPEN }, pc = { id: 2, label: "Auto-start", value: "On", turn: 1 };
  const rows = { share: [access, before, watches, fresh], airplaytv: [den, forget], airdrop: [web, remote], screencast: [pc] }[asked.split(" ").pop()];
  return { why: "", home: rows ? { here: "20/1", said: "", note: { 60: NOTE, 2: "PC 192.0.2.33" }[rows[0].id] ?? "", rows } : {} };
}

/** `script`: what somebody does there. `asked`: gets all that the page asks for. */
async function drawn(isKnown, script = "", asked = [], hasPassword = true) {
  const server = http.createServer(async (req, res) => {
    if (req.url === "/") return res.setHeader("Content-Type", "text/html").end(page.replace("</main>", `<img src="/last" alt="" hidden><script>${script}</script></main>`));
    if (req.url.endsWith(".js")) return res.setHeader("Content-Type", "text/javascript").end(file(req.url.slice(1)));
    // in real time: the page is read when all of it has come. In Chrome's virtual time a dialog does not always say that it closed
    if (req.url === "/last") return setTimeout(() => res.writeHead(404).end(), 3000);
    if (req.url !== "/settings/ask") return res.writeHead(404).end();
    let body = "";
    for await (const part of req) body += part;
    const [password, ...words] = body.split("\n"), what = words.join(" ");
    asked.push(password ? `${what} (${password})` : what);
    res.end(JSON.stringify(answer(words.includes("right") ? "service airdrop" : words.includes("ok") ? "service airplaytv" : what, isKnown, hasPassword)));
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const folder = mkdtempSync(join(tmpdir(), "streaming-test-"));
  try {
    const flags = ["--headless", "--no-first-run", "--disable-gpu", `--user-data-dir=${folder}`, "--dump-dom"];
    const { stdout } = await promisify(execFile)(CHROME, [...flags, `http://127.0.0.1:${server.address().port}/`], { timeout: 60000 });
    return stdout.slice(stdout.indexOf('id="streaming"'), stdout.indexOf("<script src"));
  } finally {
    server.closeAllConnections();
    server.close();
    rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
  }
}

test("who has logged in ends a viewer and selects a TV; a guest has both buttons, and no address", async () => {
  const [known, guest] = [await drawn(true), await drawn(false)];
  for (const html of [known, guest]) assert.ok(html.includes("<b>Browser</b>") && html.includes("With password") && !html.includes("undefined"), html);
  assert.ok(known.includes("PC, TV as before"), "a switch is an option, too");
  assert.deepEqual([known, guest].map((html) => html.includes("Password needed")), [false, true], "why he gets none");
  assert.deepEqual([known, guest].map((html) => html.includes('href="/watch/goggles-view"')), [true, false]);
  for (const its of ["End: Browser", "Select: Den", "Forget paired devices", NOTE]) assert.deepEqual([known.includes(its), guest.includes(its)], [true, true], its);
  assert.deepEqual([known, guest].map((html) => html.includes("192.0.2.33")), [true, false], "whose PC it is");
  for (const html of [known, guest]) assert.ok(!/<button[^>]*>http:/.test(html) && html.includes("Auto-start"), "an address is no button");
  for (const html of [known, guest]) assert.ok(html.includes(`<small>${OPEN}</small>`), "who may download, at the switch");
  for (const its of ["192.0.2.7"]) assert.deepEqual([known.includes(its), guest.includes(its)], [true, false], its);
});

test("without a password it says why nobody comes over the Wi-Fi", async () => {
  assert.match(await drawn(true, "", [], false), /Wi-Fi: Password needed<\/b><small>Settings, General, Device/);
});

test("what cannot be undone is asked first: Cancel does nothing, OK does it once", async () => {
  for (const [says, times] of [["Cancel", 0], ["OK", 1]]) {
    const asked = [];
    const does = `const press = (name, box = document) => [...box.querySelectorAll("button")].find((b) => b.textContent === name || b.ariaLabel === name)?.click();
      setTimeout(() => { press("Select: Forget paired devices"); document.body.dataset.asks = document.querySelector("dialog")?.textContent; press("${says}", document.querySelector("dialog") ?? document.createElement("p")); }, 1500);`;
    await drawn(true, does, asked);
    assert.equal(asked.filter((a) => a.startsWith("ok ")).length, times, `${says}: ${asked.join(" | ")}`);
  }
});

test("a guest types the password once, and each change brings it", async () => {
  const asked = [], does = `document.body.dataset.typed = 0; const presses = () => [...document.querySelectorAll("button")].find((b) => b.dataset.of === "airdrop 10 On").click();
    const answers = () => { const box = document.querySelector("dialog"), field = box.querySelector("input"); if (field) { field.value = "made up"; document.body.dataset.typed++; } box.querySelector("button").click(); };
    setTimeout(presses, 1000); setTimeout(answers, 1100); setTimeout(presses, 1700); setTimeout(answers, 1800);`;
  const html = await drawn(false, `${does} setTimeout(() => { document.querySelector("#streaming").append("typed " + document.body.dataset.typed); }, 2400);`, asked);
  assert.ok(html.includes("typed 1"), html);
  assert.deepEqual(asked.filter((a) => /^(kept )?right /.test(a)).map((a) => [a.startsWith("kept "), a.endsWith("(made up)")]), [[false, true], [true, true]], asked.join(" | "));
});

test("for a TV and a viewer's end a guest types it each time, and Cancel does nothing", async () => {
  for (const [which, its] of [["Select: Den", "ok "], ["End: Browser", "end 5"]]) {
    const asked = [], does = `const press = () => [...document.querySelectorAll("button")].find((b) => b.ariaLabel === "${which}").click();
      const answers = (word) => { const box = document.querySelector("dialog"), field = box.querySelector("input"); field.value = "made up"; [...box.querySelectorAll("button")].find((b) => b.textContent === word).click(); };
      for (const [at, word] of [[1000, "OK"], [1600, "Cancel"], [2200, "OK"]]) { setTimeout(press, at); setTimeout(() => answers(word), at + 100); }`;
    await drawn(false, does, asked);
    assert.deepEqual(asked.filter((a) => a.includes(its)).map((a) => [a.startsWith(its), a.endsWith("(made up)")]), [[true, true], [true, true]], asked.join(" | "));
  }
});
