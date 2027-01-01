// A photo for a drone's tile, from the choice of the file to what is sent, in a real browser without a window: node --test os/plugins/airdrop/photo.test.mjs
// CHROME: where it is. STILLS: a folder for pictures of the page
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, beforeEach, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";

const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const file = (name) => readFileSync(new URL(`src/${name}`, import.meta.url), "utf8");
const colors = "--back:#0a1113;--tile:#132125;--lit:#1d3438;--edge:#29444a;--text:#e8f1f0;--dim:#a5b8b8;--accent:#5fd4c4;--warn:#ffb020;--bad:#ff8a80;--row:70px;--gap:12px;--radius:20px;--pad:31px;--picture:328px;--apart:24px;--letters:34px;--small:26px;--title:52px;--shape:328/184;";
const page = `${file("head.html").replace("@theme@", colors).replaceAll("@name@", "Goggles")}${file("tabs.html").replace("@name@", "Goggles").replace('href="/settings"', '$& aria-current="page"')}<nav id="sections"></nav>
<main><div id="home" class="read" data-token="key"></div>${["icons", "photo", "home"].map((name) => `<script src="/${name}.js"></script>`).join("")}</main></body></html>`;
const POLICY = readFileSync(new URL("src/answer.rs", import.meta.url), "utf8").match(/Content-Security-Policy: ([\s\S]*?)\\r/)[1].replace(/\\\n\s*/g, "");

const [WIDE, HIGH] = [417, 286], KEY = "0123456789abcdef";
const goggles = {};
const said = (more = {}) => JSON.stringify({ why: goggles.why, beside: goggles.beside, home: { beside: goggles.beside, sections: [["My drones", "0/0"], ["Status", "16/0"], ["General", "42/0"]].map(([name, go]) => ({ name, go })), here: "32/1", mark: "1a2b", title: "Photo: mobula 7", note: "", said: "", photo: goggles.one, rows: goggles.one.picture ? [{ id: 3, label: "Remove photo", value: "", press: "Remove" }] : [], ...more } });
const server = http.createServer(async (req, res) => {
  if (req.url === "/settings") return res.setHeader("Content-Type", "text/html").setHeader("Content-Security-Policy", POLICY).end(page);
  if (req.url.endsWith(".js")) return res.setHeader("Content-Type", "text/javascript").end(file(req.url.slice(1)));
  if (req.url.endsWith(".woff2")) return res.end(readFileSync(new URL(`src${req.url}`, import.meta.url)));
  if (req.url === `/drone/${KEY}`) return res.setHeader("Content-Type", "image/jpeg").end(goggles.photo);
  const parts = [];
  for await (const part of req) parts.push(part);
  const body = Buffer.concat(parts);
  if (req.url === "/settings/ask") {
    const [, , page, row] = body.toString().split("\n");
    return res.end(said(page === "32" ? {} : { here: `${page}/${row}`, mark: undefined, title: "Other", photo: undefined, rows: [] }));
  }
  if (req.url !== "/settings/photo") return res.writeHead(404).end();
  goggles.sent.push({ token: req.headers["x-goggles"], password: req.headers["x-password"], long: Number(req.headers["content-length"]), body });
  await goggles.slow;
  const why = goggles.refuses.shift();
  if (why) return res.writeHead(409).end(why);
  goggles.one = { ...goggles.one, picture: KEY };
  res.end(said());
});

const folder = mkdtempSync(join(tmpdir(), "photo-test-"));
let chrome, socket, number = 0, chooser = null;
const waiting = new Map();
const ask = (method, params = {}) => new Promise((resolve, reject) => {
  waiting.set(++number, { resolve, reject });
  socket.send(JSON.stringify({ id: number, method, params }));
});
async function run(expression) {
  const { result, exceptionDetails } = await ask("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true, userGesture: true });
  assert.equal(exceptionDetails, undefined, JSON.stringify(exceptionDetails));
  return result.value;
}
async function until(expression) {
  for (let i = 0; i < 200; i++) { if (await run(expression)) return; await sleep(50); }
  assert.fail(`never: ${expression}`);
}
async function still(name) {
  if (process.env.STILLS) writeFileSync(join(process.env.STILLS, `${name}.png`), Buffer.from((await ask("Page.captureScreenshot")).data, "base64"));
}

before(async () => {
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  chrome = spawn(CHROME, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${folder}`, "--no-first-run", "--disable-gpu", "about:blank"]);
  const port = await new Promise((done, fail) => {
    let text = "";
    chrome.once("error", fail);
    chrome.stderr.on("data", (d) => {
      text += d;
      const at = /127\.0\.0\.1:(\d+)\/devtools/.exec(text);
      if (at) done(at[1]);
    });
  });
  const [tab] = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).filter((t) => t.type === "page");
  socket = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((done) => socket.addEventListener("open", done));
  socket.addEventListener("message", ({ data }) => {
    const { id, method, params, result, error } = JSON.parse(data), asked = waiting.get(id);
    if (method === "Page.fileChooserOpened") chooser = params.backendNodeId;
    waiting.delete(id);
    if (error) asked?.reject(new Error(error.message)); else asked?.resolve(result);
  });
  await ask("Page.enable");
  await ask("DOM.enable");
  await ask("Page.setInterceptFileChooserDialog", { enabled: true });
});
after(async () => {
  socket?.close();
  if (chrome?.kill()) await new Promise((done) => chrome.once("exit", done));
  server.closeAllConnections();
  server.close();
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
});
beforeEach(async () => {
  Object.assign(goggles, { why: "", beside: false, slow: null, sent: [], refuses: [], one: { name: "mobula 7", about: "Analog, R5", picture: "" } });
  await ask("Emulation.setDeviceMetricsOverride", { width: 1100, height: 760, deviceScaleFactor: 1, mobile: false });
  await ask("Page.navigate", { url: "about:blank" });
  await ask("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/settings#32/1` });
  await until(`document.querySelector?.("#home .drone button")`);
});

/** A picture as a phone makes it, by the browser itself: red at the left, blue at the right, green lines above and below. */
const made = (w, h) => run(`(() => { const s = Object.assign(document.createElement("canvas"), { width: ${w}, height: ${h} }), c = s.getContext("2d");
  c.fillStyle = "#f00"; c.fillRect(0, 0, ${w} / 2, ${h}); c.fillStyle = "#00f"; c.fillRect(${w} / 2, 0, ${w} / 2, ${h});
  c.fillStyle = "#0f0"; c.fillRect(0, 0, ${w}, ${h} * .03); c.fillRect(0, ${h} * .97, ${w}, ${h}); return s.toDataURL("image/jpeg", .95).split(",")[1]; })()`).then((text) => Buffer.from(text, "base64"));
/** With what a phone writes into it: that it lies on its side, and where it was taken. */
function with_exif(jpeg, turned) {
  const tiff = Buffer.from([0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, turned, 0, 0, 0, 0, 0, 0]);
  const data = Buffer.concat([Buffer.from("Exif\0\0"), tiff, Buffer.from("GPS 47.3769 N 8.5417 E")]), long = Buffer.alloc(2);
  long.writeUInt16BE(data.length + 2);
  return Buffer.concat([jpeg.subarray(0, 2), Buffer.from([0xff, 0xe1]), long, data, jpeg.subarray(2)]);
}
async function choose(bytes, name = "photo.jpg") {
  writeFileSync(join(folder, name), bytes);
  chooser = null;
  await run(`document.querySelector("#home .drone button").click()`);
  while (!chooser) await sleep(20);
  await ask("DOM.setFileInputFiles", { backendNodeId: chooser, files: [join(folder, name)] });
}
const press = (text) => run(`[...document.querySelectorAll("dialog button")].find((b) => b.textContent === ${JSON.stringify(text)}).click()`);
async function sent() {
  while (!goggles.sent.length) await sleep(20);
  const { body, ...more } = goggles.sent.at(-1);
  let at = 0;
  const words = [0].map(() => { const end = body.indexOf(10, at), word = body.toString("utf8", at, end); at = end + 1; return word; });
  const picture = body.subarray(at);
  const color = (x, y) => { const p = picture.readUInt16LE(8 + (y * WIDE + x) * 2); return [p >> 11, p >> 5 & 63, p & 31].map((n, i) => n > [31, 63, 31][i] * .8 ? 1 : n < [31, 63, 31][i] * .2 ? 0 : "?").join(""); };
  return { ...more, body, words, picture, color };
}

test("a photo of a phone: upright, its middle, and only its pixels", async () => {
  goggles.photo = await made(WIDE, HIGH);
  // it lies on its side: what is left in the file is above
  await choose(with_exif(await made(1600, 1200), 6));
  await until(`document.querySelector("dialog")?.open`);
  await still("web-crop-plain");
  await press("Save");
  const got = await sent();
  assert.deepEqual(got.words, ["1.1a2b"]);
  assert.equal(got.token, "key");
  assert.equal(got.long, got.body.length);
  assert.equal(got.picture.length, 8 + WIDE * HIGH * 2);
  assert.deepEqual([got.picture.toString("latin1", 0, 4), got.picture.readUInt16LE(4), got.picture.readUInt16LE(6)], ["TGP1", WIDE, HIGH]);
  assert.deepEqual([got.color(208, 20), got.color(208, 265)], ["100", "001"]);
  for (const left of ["GPS", "Exif", "JFIF"]) assert.equal(got.body.indexOf(left), -1, left);
  await until(`document.querySelector("#home .drone button").textContent === "Change" && document.querySelector(".own img")?.naturalWidth === ${WIDE}`);
  await still("web-photo");
  assert.equal(await run(`document.querySelectorAll("dialog, input[type=file]").length`), 0);
});

test("moved and larger, and never beyond its sides", async () => {
  await choose(await made(1200, 900), "wide.jpg");
  await until(`document.querySelector("dialog")?.open`);
  const { x, y, width } = await run(`document.querySelector(".cut div").getBoundingClientRect().toJSON()`);
  const mouse = (type, dx, dy) => ask("Input.dispatchMouseEvent", { type, x: x + 100 + dx, y: y + 100 + dy, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1 });
  await run(`(() => { const s = document.querySelector(".cut input"); s.value = 2; s.dispatchEvent(new Event("input")); })()`);
  // half a tile to the right: the red half fills it
  await mouse("mousePressed", 0, 0);
  await mouse("mouseMoved", width / 2, 0);
  await mouse("mouseReleased", width / 2, 0);
  // and down, far beyond the side
  await run(`(() => { const f = document.querySelector(".cut div"); for (let i = 0; i < 100; i++) f.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp" })); })()`);
  await press("Save");
  const got = await sent();
  assert.deepEqual([got.color(5, 140), got.color(405, 140), got.color(5, 3), got.color(405, 280)], ["100", "100", "010", "100"]);
});

test("cancelled, or no picture: nothing is sent, and it says why", async () => {
  await choose(await made(500, 400), "small.jpg");
  await until(`document.querySelector("dialog")?.open`);
  await press("Cancel");
  await until(`!document.querySelector("dialog")`);
  await choose(Buffer.from("no picture at all"), "text.jpg");
  await until(`document.querySelector(".note").textContent === "Image not readable"`);
  assert.equal(goggles.sent.length, 0);
});

test("no photo: no empty box", async () => {
  assert.equal(await run(`document.querySelectorAll(".own").length`), 0);
  goggles.one = { ...goggles.one, picture: "00000000000000aa" };
  goggles.photo = null;
  await until(`document.querySelector("#home .drone button").textContent === "Change"`);
  await until(`!document.querySelector(".own")`);
});

test("a drone about: one can be chosen where Home says so", async () => {
  Object.assign(goggles, { why: "Drone armed", beside: true });
  await sleep(1300);
  assert.equal(await run(`document.querySelector("#home .drone button").disabled`), false);
  goggles.beside = false;
  await until(`document.querySelector(".note").textContent === "Read only: Drone armed"`);
  assert.equal(await run(`document.querySelector("#home .drone button").disabled`), true);
});

test("a guest types the password for each photo, and without it none is sent", async () => {
  goggles.one = { name: "mobula 7", about: "Analog, R5", sure: 1 };
  await sleep(1300);
  const password = async (text, word) => {
    await until(`!!document.querySelector("dialog input[type=password]")`);
    await run(`document.querySelector("dialog input[type=password]").value = ${JSON.stringify(text)}`);
    await press(word);
  };
  const cut = async () => { await choose(await made(500, 400), "small.jpg"); await until(`document.querySelector("dialog.cut")?.open`); await press("Save"); };
  await cut();
  await password("made up:1", "Cancel");
  await sleep(300);
  assert.equal(goggles.sent.length, 0);
  for (const [text, hex] of [["made up:1", "6d6164652075703a31"], ["é", "c3a9"]]) {
    goggles.sent = [];
    await cut();
    await password(text, "OK");
    assert.equal((await sent()).password, hex);
    goggles.one = { ...goggles.one, picture: "" };
    await sleep(300);
  }
});

test("another section chosen during the upload: it stays", async () => {
  let go;
  goggles.slow = new Promise((done) => { go = done; });
  await choose(await made(500, 400), "small.jpg");
  await until(`document.querySelector("dialog")?.open`);
  await press("Save");
  await sent();
  await run(`location.hash = "42/0"`);
  await sleep(100);
  go();
  await until(`document.querySelector("h1").textContent === "Other"`);
  await sleep(1300);
  assert.equal(await run(`document.querySelector("h1").textContent`), "Other");
});

test("refused by the goggles: said long enough to read, and the page goes on", async () => {
  goggles.refuses = ["Receiver on"];
  await choose(await made(500, 400), "small.jpg");
  await until(`document.querySelector("dialog")?.open`);
  await press("Save");
  await until(`document.querySelector(".note").textContent === "Receiver on"`);
  await sleep(2500);
  assert.equal(await run(`document.querySelector(".note").textContent`), "Receiver on");
  await until(`document.querySelector(".note").hidden`);
});
