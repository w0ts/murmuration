// The Screen tab in a real browser without a window, on goggles that are made up: node --test os/plugins/airdrop/scroll.test.mjs
// CHROME: where it is
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, beforeEach, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";

const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const file = (name) => readFileSync(new URL(`src/${name}`, import.meta.url), "utf8");
const button = (id) => `<button id="${id}" data-icon="down"></button>`;
const page = `${file("head.html")}<div class="tabs">${button("feed")}${button("keys")}${button("full")}</div>${button("arrow")}${button("turn")}<main><p class="note" id="why"></p><p id="small" hidden></p>
<canvas width="960" height="540"></canvas><video muted playsinline disableremoteplayback hidden></video>${file("pad.html").replace("@token@", "1")}
${["icons", "film", "screen"].map((name) => `<script src="/${name}.js"></script>`).join("")}</main></body></html>`;

/** What the page has asked for, and what Home says to it. */
const goggles = { words: [], heard: [], last: {}, slows: [], loses: 0, breaks: 0, most: 0, off: "", first: 0, slow: 0, watcher: null, isDark: false, asked: [], runs: false, asking: 0, slowAll: false, ahead: 5e6, says: [], no: "", token: "1", slowPage: 0 };
const record = (kind, text) => {
  const body = Buffer.concat([Buffer.from(kind), Buffer.from(text)]), long = Buffer.alloc(4);
  long.writeUInt32LE(body.length);
  return Buffer.concat([long, body]);
};
/** A strip of 960 x 540, all grey. */
const PICTURE = Buffer.concat([Buffer.from([192, 3, 28, 2, 0, 0]), Buffer.from("/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDACgcHiMeGSgjISMtKygwPGRBPDc3PHtYXUlkkYCZlo+AjIqgtObDoKrarYqMyP/L2u71////m8H////6/+b9//j/wAALCAAIAAgBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAAAP/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AP//Z", "base64")]);
/** One picture of a video, whole in itself: the same again and again. */
const KEY = Buffer.from("AAAAAQkQAAAAAWdkEAusuFG/JgIgAAADACAAAAeAgAAAAAFo7g8siwAAAWWIhAS//ujJ/MsrRN3T6cOWUK9pxzCPR0w6vUco+Q2riUyd9khRleSt1VbJAZcABgwWpXE=", "base64");
function video(ms) {
  const head = Buffer.alloc(5);
  head[0] = 1;
  head.writeUInt32LE(ms, 1);
  return record("V", Buffer.concat([head, KEY]));
}
const shows = (number) => goggles.watcher.write(record("N", String(number)));
const server = http.createServer(async (req, res) => {
  // as the goggles do it. On a line that it has used before, the browser says a lost word again by itself
  res.setHeader("Connection", "close");
  if (req.url === "/screen") await sleep(goggles.slowPage);
  if (req.url === "/screen") return res.setHeader("Content-Type", "text/html").end(page.replace(/data-token="[^"]*"/, `data-token="${goggles.token}"`));
  if (req.url.endsWith(".js")) return res.setHeader("Content-Type", "text/javascript").end(file(req.url.slice(1)));
  if (["/screen/film", "/screen/feed", "/screen/live"].includes(req.url)) {
    goggles.watcher = res;
    goggles.asked.push(req.url);
    res.write(record("T", ""));
    if (goggles.runs && req.url !== "/screen/live") {
      let ms = 0;
      if (req.url === "/screen/feed") res.write(record("S", Buffer.from([64, 0, 64, 0, 1])));
      res.write(video(ms));
      const timer = setInterval(() => res.write(video(ms += 33)), 33);
      res.once("close", () => clearInterval(timer));
      return shows(100);
    }
    if (!goggles.isDark) res.write(record("P", PICTURE));
    return goggles.isMute || shows(100);
  }
  if (req.url !== "/settings/ask") return res.writeHead(404).end();
  let body = "";
  for await (const part of req) body += part;
  const [, , who, n, word, ...earlier] = body.split("\n"), came = Date.now(), answer = goggles.says.shift();
  goggles.most = Math.max(goggles.most, ++goggles.asking);
  res.once("close", () => { goggles.asking--; });
  if (req.headers["x-goggles"] !== goggles.token) return res.writeHead(409).end("Page expired. Reload");
  if (goggles.breaks) { goggles.breaks--; return void res.destroy(); }
  if (goggles.loses) { goggles.loses--; return void setTimeout(() => res.destroy(), 400); }
  const late = goggles.slows.shift();
  if (late) await sleep(late);
  // as Home does it: a word that was overtaken does not count
  for (const line of [...earlier, `${n} ${word}`]) {
    const at = line.indexOf(" "), said = line.slice(at + 1);
    const [number, pressed] = line.slice(0, at).split(",").map(Number);
    if (goggles.last.who === who && number <= goggles.last.n) continue;
    goggles.last = { who, n: number };
    goggles.heard.push({ said, at: Date.now(), pressed });
    if (said) goggles.words.push(said);
  }
  if (word || goggles.slowAll) await sleep(goggles.slow);
  if (answer) await sleep(answer.wait);
  const point = word.split("@")[1]?.split(","), seen = point ? point[2] : word.split("#")[1];
  res.end(JSON.stringify({ why: "", home: { off: answer?.off ?? goggles.off, at: came + goggles.ahead, ...((seen && Number(seen) < goggles.first) || answer?.late ? { late: true } : {}), ...(goggles.no ? { no: goggles.no } : {}) } }));
});

const folder = mkdtempSync(join(tmpdir(), "scroll-test-"));
let chrome, socket, number = 0;
const waiting = new Map();
const ask = (method, params = {}) => new Promise((resolve, reject) => {
  waiting.set(++number, { resolve, reject });
  socket.send(JSON.stringify({ id: number, method, params }));
});
const run = async (expression) => (await ask("Runtime.evaluate", { expression, returnByValue: true })).result.value;
const large = (width, height, screen = {}) => ask("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false, ...screen });
/** The same page, but the whole screen is that of a phone, held upright unless `type` says else. */
const phone = (width, height, type = width > 500 ? "landscapePrimary" : "portraitPrimary") => large(width, height, { screenWidth: 400, screenHeight: 844, screenOrientation: { type, angle: type === "portraitPrimary" ? 0 : 90 } });

before(async () => {
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  chrome = spawn(CHROME, ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${folder}`, "--no-first-run", "--disable-gpu", "about:blank"]);
  const port = await new Promise((done, fail) => {
    let said = "";
    chrome.once("error", fail);
    chrome.stderr.on("data", (d) => {
      said += d;
      const at = /127\.0\.0\.1:(\d+)\/devtools/.exec(said);
      if (at) done(at[1]);
    });
  });
  const [tab] = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).filter((t) => t.type === "page");
  socket = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((done) => socket.addEventListener("open", done));
  socket.addEventListener("message", ({ data }) => {
    const { id, result, error } = JSON.parse(data), asked = waiting.get(id);
    waiting.delete(id);
    if (error) asked?.reject(new Error(error.message)); else asked?.resolve(result);
  });
  await ask("Page.enable");
  await ask("Emulation.setTouchEmulationEnabled", { enabled: true });
});
after(async () => {
  socket?.close();
  if (chrome?.kill()) await new Promise((done) => chrome.once("exit", done));
  server.closeAllConnections();
  server.close();
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
});
async function open() {
  goggles.watcher = null;
  await ask("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/screen` });
  while (!goggles.watcher) await sleep(20);
  await sleep(300);
}
beforeEach(async () => {
  Object.assign(goggles, { words: [], heard: [], slows: [], loses: 0, breaks: 0, most: 0, slowAll: false, ahead: 5e6, says: [], token: "1", slowPage: 0, off: "", no: "", first: 0, slow: 0, watcher: null, isDark: false, asked: [], runs: false });
  // a row is 41 points high
  await large(960, 540);
  await ask("Emulation.setPageScaleFactor", { pageScaleFactor: 1 });
  await open();
  // the picture alone, but for the tests of the keys
  if (await run(`const was = localStorage.getItem("pad"); localStorage.setItem("pad", "hidden"); was !== "hidden"`)) await open();
});

/** Each on its own: the browser joins those that come together. Whether the page kept it to itself. */
const wheel = (deltaY, more = {}) => run(`!document.querySelector("canvas").dispatchEvent(new WheelEvent("wheel",
  ${JSON.stringify({ deltaY, clientX: 480, clientY: 270, bubbles: true, cancelable: true, ...more })}))`);
const touch = (type, ...points) => ask("Input.dispatchTouchEvent", { type, touchPoints: points.map(([x, y], id) => ({ x, y, id })) });
async function drag(...points) {
  await touch("touchStart", points[0]);
  for (const point of points.slice(1)) {
    await touch("touchMove", point);
    await sleep(100);
  }
  await touch("touchEnd");
  await sleep(150);
}
const mouse = (type, x, y) => ask("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
const names = () => goggles.words.map((w) => w.split(/[@#]/)[0]);

test("the wheel: a row down, a row up", async () => {
  await ask("Input.dispatchMouseEvent", { type: "mouseWheel", x: 480, y: 270, deltaX: 0, deltaY: 100 });
  await sleep(400);
  assert.deepEqual(goggles.words, ["down@960,540,100"]);
  assert.equal(await wheel(-100), true, "the page itself does not scroll");
  await sleep(300);
  assert.deepEqual(names(), ["down", "up"]);
});

test("small steps of a trackpad add up, and rest makes them new", async () => {
  for (let i = 0; i < 4; i++) await wheel(9);
  await sleep(100);
  assert.deepEqual(names(), []);
  await wheel(9);
  await sleep(100);
  assert.deepEqual(names(), ["down"]);
  await wheel(30);
  await sleep(300);
  await wheel(30);
  await sleep(100);
  assert.deepEqual(names(), ["down"]);
});

test("sideways, and with a key held it is not for the goggles", async () => {
  assert.equal(await wheel(60, { deltaX: 80 }), false);
  assert.equal(await wheel(0, { deltaX: 300 }), false);
  assert.equal(await wheel(300, { ctrlKey: true }), false);
  assert.equal(await run(`document.getElementById("pad").dispatchEvent(new WheelEvent("wheel", { deltaY: 300, bubbles: true, cancelable: true }))`), true);
  await sleep(200);
  assert.deepEqual(goggles.words, []);
});

test("a throw is not saved up, and ends with the hand", async () => {
  goggles.slow = 100;
  const start = Date.now();
  while (Date.now() - start < 600) {
    await wheel(400);
    await sleep(8);
  }
  const then = goggles.words.length;
  assert.ok(then >= 3 && then <= 11, `${then}`);
  await sleep(600);
  assert.ok(goggles.words.length <= then + 1, "it goes on");
  // the trackpad rolls on by itself, less and less
  goggles.slow = 0;
  goggles.words = [];
  for (let by = 400; by > 5; by *= 0.95) {
    await wheel(by);
    await sleep(12);
  }
  // all of it would be some 20 rows
  assert.ok(goggles.words.length <= 8, `${goggles.words.length}`);
  // some of them come as one: every 2nd, 3rd, 4th
  for (const n of [2, 3, 4]) {
    await sleep(300);
    goggles.words = [];
    for (let by = 400, i = 1; by > 5; by *= 0.95, i++) {
      await sleep(12);
      if (i % n) await wheel(i % n === 1 && i > 1 ? by + by / 0.95 : by);
    }
    assert.ok(goggles.words.length <= 8, `${n}: ${goggles.words.length}`);
  }
});

test("a hand that goes on slowly after a fast start still scrolls", async () => {
  for (let by = 60; by > 12; by *= 0.8) await wheel(by);
  await sleep(100);
  goggles.words = [];
  for (let i = 0; i < 40; i++) {
    await wheel(12 + i % 2);
    await sleep(12);
  }
  assert.ok(goggles.words.length >= 4, `${goggles.words.length}`);
});

test("a throw ends as soon where a busy browser says it all in few events", async () => {
  for (let i = 0; i < 6; i++) { await wheel(240); await sleep(62); }
  goggles.words = [];
  for (let by = 220; by > 1; by *= 0.85) { await wheel(Math.round(by)); await sleep(62); }
  assert.ok(goggles.words.length <= 8, `${goggles.words.length}`);
});

test("a hand that brakes is followed again soon", async () => {
  for (let i = 0; i < 25; i++) { await wheel(60); await sleep(12); }
  for (let i = 0; i < 50; i++) { await wheel(8); await sleep(12); }
  goggles.words = [];
  for (let i = 0; i < 40; i++) { await wheel(8); await sleep(12); }
  await sleep(100);
  assert.ok(goggles.words.length >= 6, `${goggles.words.length}`);
});

test("each slow notch of any mouse counts, also after fast ones", async () => {
  for (let i = 0; i < 5; i++) { await wheel(100); await sleep(5); }
  await sleep(125);
  goggles.words = [];
  for (const gap of [125, 90, 110, 140, 180]) { await wheel(100); await sleep(gap); }
  assert.equal(goggles.words.length, 5);
});

test("each slow notch of a mouse on a Mac is a row", async () => {
  for (const by of [4.000244140625, 4.000244140625, 12.0001220703125]) {
    await wheel(by);
    await sleep(300);
  }
  assert.deepEqual(names(), ["down", "down", "down"]);
});

test("a browser that is zoomed in moves its own view", async () => {
  await ask("Emulation.setPageScaleFactor", { pageScaleFactor: 2 });
  await sleep(200);
  assert.equal(await wheel(200), false);
  assert.equal(await run(`getComputedStyle(document.querySelector("canvas")).touchAction`), "manipulation");
  assert.deepEqual(goggles.words, []);
  await ask("Emulation.setPageScaleFactor", { pageScaleFactor: 1 });
  await sleep(200);
  assert.equal(await wheel(200), true);
  await sleep(200);
});

test("a finger draws the page, and that is no click", async () => {
  await drag([480, 400], [480, 380], [480, 330], [480, 280]);
  assert.deepEqual(goggles.words, ["down@960,800,100", "down@960,800,100"]);
  goggles.words = [];
  await drag([480, 100], [480, 120], [480, 170]);
  assert.deepEqual(names(), ["up"]);
  goggles.words = [];
  await drag([400, 270], [440, 275], [520, 280], [520, 400]);
  assert.deepEqual(goggles.words, [], "sideways");
  // it rests for long afterwards
  await touch("touchStart", [480, 400]);
  await touch("touchMove", [480, 380]);
  await sleep(700);
  await touch("touchEnd");
  await sleep(100);
  assert.deepEqual(goggles.words, []);
});

test("a tap, a long touch and the mouse press as before", async () => {
  await drag([480, 270]);
  assert.deepEqual(goggles.words, ["ok@960,540,100"]);
  goggles.words = [];
  await touch("touchStart", [200, 270]);
  await sleep(600);
  await touch("touchEnd");
  await sleep(1000);
  assert.ok(goggles.words.length > 2 && goggles.words.every((w) => w === "ok@400,540,100"), "held");
  goggles.words = [];
  await mouse("mousePressed", 700, 100);
  await mouse("mouseReleased", 700, 100);
  await sleep(150);
  assert.deepEqual(goggles.words, ["ok@1400,200,100"]);
  // a mouse that is drawn does nothing
  goggles.words = [];
  await sleep(400);
  await mouse("mousePressed", 300, 100);
  await mouse("mouseMoved", 300, 300);
  await mouse("mouseReleased", 300, 300);
  await sleep(150);
  assert.deepEqual(goggles.words, []);
});

test("two fingers are the browser's", async () => {
  assert.equal(await run(`getComputedStyle(document.querySelector("canvas")).touchAction`), "pinch-zoom");
  await touch("touchStart", [480, 400]);
  await touch("touchMove", [480, 380]);
  await touch("touchStart", [480, 380], [300, 300]);
  await touch("touchMove", [480, 200], [300, 400]);
  await touch("touchEnd");
  await sleep(150);
  assert.deepEqual(goggles.words, []);
});

test("rows that move have no number yet, and another page ends it", async () => {
  await wheel(50);
  shows("");
  await sleep(100);
  await wheel(50);
  await sleep(100);
  assert.deepEqual(goggles.words, ["down@960,540,100", "down@960,540,100"]);
  // another page is on the goggles: one word is refused, and the hand has to rest first
  goggles.first = 300;
  for (let i = 0; i < 10; i++) {
    await wheel(50);
    await sleep(70);
    if (i === 4) shows(300);
  }
  assert.equal(goggles.words.length, 3);
  assert.equal(await run(`document.getElementById("late").hidden`), true);
  await sleep(250);
  await wheel(50);
  await sleep(100);
  assert.equal(goggles.words.at(-1), "down@960,540,300");
  // a finger that rests while the page changes does not go on there
  goggles.words = [];
  await touch("touchStart", [480, 400]);
  await touch("touchMove", [480, 380]);
  goggles.first = 400;
  shows("");
  shows(400);
  await sleep(100);
  for (const y of [330, 280, 230, 180]) {
    await touch("touchMove", [480, y]);
    await sleep(70);
  }
  await touch("touchEnd");
  assert.deepEqual(goggles.words, ["down@960,800,300"]);
});

test("while the buttons do not count, nor does this", async () => {
  goggles.off = "drone connected";
  await sleep(1200);
  assert.equal(await wheel(200), true);
  assert.equal(await run(`document.getElementById("off").classList.contains("hit")`), true);
  await drag([480, 400], [480, 300], [480, 200]);
  assert.deepEqual(goggles.words, []);
});

test("one button does nothing: the page says why, and the others still count", async () => {
  goggles.no = "Log in to change";
  const says = () => run(`document.getElementById("late").hidden ? "" : document.getElementById("late").textContent`);
  const press = async (key) => { for (const type of ["keydown", "keyup"]) await run(`dispatchEvent(new KeyboardEvent("${type}", { key: "${key}", bubbles: true, cancelable: true }))`); };
  await press("ArrowUp");
  await sleep(300);
  assert.equal(await says(), "Log in to change");
  goggles.no = "";
  goggles.words = [];
  await press("Escape");
  await sleep(300);
  assert.ok(goggles.words.some((w) => w.startsWith("back")), goggles.words.join());
  assert.equal(await run(`document.getElementById("off").classList.contains("hit")`), false);
});

// ---- the keys beside the picture ----

const boxesOf = () => run(`[...document.querySelectorAll("#pad button")].map((b) => { const { left, top, right, bottom, width, height } = b.getBoundingClientRect(); return { key: b.dataset.key, left, top, right, bottom, width, height }; })`);
const isSeen = async () => (await boxesOf())[0].width > 0;
const middle = (b) => [(b.left + b.right) / 2, (b.top + b.bottom) / 2];
/** Where the picture itself is on the page that is not turned. */
const pictureBox = () => run(`(() => { const c = document.querySelector("canvas").getBoundingClientRect(), s = Math.min(c.width / 1920, c.height / 1080), left = c.left + (c.width - 1920 * s) / 2, top = c.top + (c.height - 1080 * s) / 2; return { left, top, right: left + 1920 * s, bottom: top + 1080 * s, width: 1920 * s }; })()`);
/** As it is at first: with the keys. */
async function withKeys(width, height, set = large) {
  await set(width, height);
  await run("localStorage.clear()");
  await open();
}

test("six keys, each pressed and held, and never what is below", async () => {
  await withKeys(1180, 700);
  const all = await boxesOf();
  assert.deepEqual(all.map((b) => b.key), ["up", "left", "ok", "right", "down", "back"]);
  assert.ok(all.every((b) => b.width >= 44 && b.height >= 44 && b.left === all[0].left), "one column");
  assert.ok(all.every((b, i) => !i || b.top >= all[i - 1].bottom));
  for (const b of all) {
    goggles.words = [];
    await drag(middle(b));
    assert.deepEqual(names(), [b.key]);
  }
  goggles.words = [];
  await mouse("mousePressed", ...middle(all[5]));
  await sleep(700);
  await mouse("mouseReleased", ...middle(all[5]));
  await sleep(100);
  assert.ok(goggles.words.length >= 3 && names().every((w) => w === "back"), "held");
  const { length } = goggles.words;
  await sleep(400);
  assert.equal(goggles.words.length, length, "let go");
  // Enter is still the goggles'
  assert.equal(await run("document.activeElement === document.body"), true);
  // between them, and the wheel on them
  goggles.words = [];
  await sleep(400);
  await drag([middle(all[5])[0], all[5].top - 6]);
  // Chrome gives it to the nearest key
  assert.ok(goggles.words.every((w) => !w.startsWith("ok@")), `${goggles.words}`);
  goggles.words = [];
  await ask("Input.dispatchMouseEvent", { type: "mouseWheel", x: middle(all[2])[0], y: middle(all[2])[1], deltaX: 0, deltaY: 300 });
  await sleep(200);
  assert.deepEqual(goggles.words, []);
  assert.deepEqual(await run(`(({ touchAction, userSelect }) => [touchAction, userSelect])(getComputedStyle(document.querySelector("#pad button")))`), ["none", "none"]);
});

test("a finger that leaves its key lets go, and a second finger has its own", async () => {
  await withKeys(1180, 700);
  const [up, , , , down] = await boxesOf(), held = () => run(`document.querySelector("#pad .down")?.dataset.key ?? ""`);
  await touch("touchStart", middle(up));
  await touch("touchMove", [up.left + 5, up.top + 5]);
  assert.equal(await held(), "up", "on its key");
  await touch("touchMove", [up.left - 60, up.top]);
  await sleep(100);
  assert.equal(await held(), "");
  await touch("touchMove", middle(up));
  await sleep(300);
  assert.equal(await held(), "", "nor again before it is lifted");
  await touch("touchEnd");
  await sleep(100);
  const { length } = goggles.words;
  await sleep(500);
  assert.equal(goggles.words.length, length);
  // the first one is lifted while the second one stays
  await touch("touchStart", middle(up));
  await ask("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [up, down].map((b, id) => ({ x: middle(b)[0], y: middle(b)[1], id })) });
  assert.equal(await held(), "down");
  await ask("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: middle(down)[0], y: middle(down)[1], id: 1 }] });
  await sleep(100);
  assert.equal(await held(), "down");
  // the goggles say no more
  goggles.off = "drone connected";
  await sleep(500);
  assert.equal(await held(), "");
  assert.equal(await isSeen(), false);
  await touch("touchEnd");
});

test("the keys are there while they count, and as chosen", async () => {
  goggles.isDark = true;
  await withKeys(1180, 700);
  assert.equal(await isSeen(), false, "no picture so far");
  goggles.watcher.write(record("P", PICTURE));
  await sleep(100);
  assert.equal(await isSeen(), true);
  const before = await pictureBox();
  goggles.watcher.write(record("T", "Screen not available"));
  await sleep(100);
  assert.equal(await isSeen(), false, "no picture");
  assert.deepEqual(await pictureBox(), before, "it does not jump");
  goggles.watcher.write(record("T", ""));
  await sleep(100);
  goggles.isDark = false;
  await run(`document.getElementById("keys").click()`);
  assert.equal(await isSeen(), false);
  const { left, right } = await pictureBox();
  assert.ok(Math.abs(left - (1180 - right)) < 1, "in the middle again");
  await open();
  assert.equal(await isSeen(), false, "remembered");
  await run(`document.getElementById("keys").click()`);
  assert.equal(await isSeen(), true);
  await open();
  assert.equal(await isSeen(), true);
  for (const isThere of [false, true]) {
    for (const type of ["keyDown", "keyUp"]) await ask("Input.dispatchKeyEvent", { type, key: "i", code: "KeyI" });
    assert.equal(await isSeen(), isThere, "the key I");
  }
  // on a low page, too, the open tabs lie on no key
  await large(844, 340);
  await run(`document.getElementById("arrow").click()`);
  await sleep(300);
  const bar = await boxOf(".tabs"), all = await boxesOf();
  assert.ok(all[0].top >= bar.bottom && all[5].bottom <= 340, `${bar.bottom} ${all[0].top} ${all[5].bottom}`);
});

test("the keys cost no picture where there is black, and lie on none of it", async () => {
  const most = (w, h) => Math.min(w, h * 16 / 9);
  // tablets, phones and windows: how much smaller the picture may be
  for (const [w, h, less] of [[1180, 612, 0], [1180, 634, 0], [1180, 700, 0.045], [820, 1106, 0], [852, 393, 0], [844, 340, 0], [390, 664, 0], [667, 375, 0.08], [1024, 580, 0.05]]) {
    await withKeys(w, h);
    const p = await pictureBox(), all = await boxesOf(), scale = p.width / most(w, h);
    assert.ok(scale >= 0.999 - less, `${w} x ${h}: ${scale}`);
    assert.ok(all.every((b) => b.width >= 44 && b.height >= 44 && b.right <= w && b.bottom <= h && b.top >= 0 && b.right > w - 12), `${w} x ${h}`);
    assert.ok(all.every((b) => b.left >= p.right - 0.5 || b.top >= p.bottom), `${w} x ${h}: over the picture`);
    goggles.words = [];
    await sleep(400);
    await drag([p.left + p.width * 0.75, p.top + 20]);
    assert.ok(goggles.words[0]?.includes("@"), `${w} x ${h}: ${goggles.words}, ${await run("document.getElementById(\"late\").textContent")}`);
    const [x] = goggles.words[0].split("@")[1].split(",").map(Number);
    assert.ok(Math.abs(x - 1440) <= 4, `${w} x ${h}: ${goggles.words[0]}`);
  }
});

test("with a mouse the keys are small where they would cost picture", async () => {
  await ask("Emulation.setTouchEmulationEnabled", { enabled: false });
  try {
    for (const [w, h, wide] of [[1440, 810, 26], [1440, 760, 44]]) {
      await withKeys(w, h);
      const [b] = await boxesOf(), p = await pictureBox();
      assert.equal(b.width, wide);
      assert.ok(p.width / Math.min(w, h * 16 / 9) > 0.975 && b.left >= p.right - 0.5);
    }
  } finally { await ask("Emulation.setTouchEmulationEnabled", { enabled: true }); }
});

test("beside a notch the picture and the keys are clear of it", async () => {
  await ask("Emulation.setSafeAreaInsetsOverride", { insets: { left: 59, right: 59, bottom: 21, top: 0 } });
  try {
    await withKeys(852, 393);
    const p = await pictureBox(), all = await boxesOf();
    assert.ok(p.left >= 59 && all.every((b) => b.right <= 852 - 59 && b.left >= p.right - 0.5), JSON.stringify([p, all[0]]));
    await sleep(400);
    await drag([p.left + p.width / 4, p.top + p.width / 8]);
    const [x, y] = goggles.words[0].split("@")[1].split(",").map(Number);
    assert.ok(Math.abs(x - 480) <= 4 && Math.abs(y - 240) <= 4, goggles.words[0]);
  } finally { await ask("Emulation.setSafeAreaInsetsOverride", { insets: { left: 0, right: 0, bottom: 0, top: 0 } }); }
});

// ---- a phone held upright ----

const isTurned = () => run(`document.body.classList.contains("turned")`);
const boxOf = (what) => run(`(({ left, top, right, bottom, width, height }) => ({ left, top, right, bottom, width, height }))(document.querySelector("${what}").getBoundingClientRect())`);
/** A phone of 400 x 720: the picture is 1280 x 720 thirds of the goggles' across, and fills 711 x 400 of it. */
async function hold(width = 400, height = 720) {
  await phone(width, height);
  await run(`localStorage.clear(); localStorage.setItem("pad", "hidden")`);
  await open();
}
/** The goggles' point on the turned page: its top is at the right. */
const at = (x, y) => [400 - y * 400 / 1080, (720 - 1920 * 400 / 1080) / 2 + x * 400 / 1080];
const near = (word, x, y) => {
  const [a, b] = word.split("@")[1].split(",").map(Number);
  assert.ok(Math.abs(a - x) <= 4 && Math.abs(b - y) <= 4, `${word} for ${x},${y}`);
};

test("an upright phone has the picture across, until it turns the page itself", async () => {
  await hold();
  assert.equal(await isTurned(), true);
  const c = await boxOf("canvas");
  assert.deepEqual([c.left, c.top, c.width, c.height], [0, 0, 400, 720]);
  assert.equal(await run("document.documentElement.scrollHeight <= innerHeight && document.documentElement.scrollWidth <= innerWidth"), true);
  await phone(720, 400);
  await sleep(150);
  assert.equal(await isTurned(), false, "straight at once");
  assert.equal((await boxOf("canvas")).width, 720);
  assert.equal((await boxOf("#turn")).width, 0);
  await phone(400, 720);
  await sleep(150);
  assert.equal(await isTurned(), true);
  // half the screen of a phone held across
  await phone(400, 360, "landscapePrimary");
  await sleep(150);
  assert.equal(await isTurned(), false);
  await phone(400, 720);
  await sleep(150);
  assert.equal(await isTurned(), true);
  // the address bar, and a keyboard that leaves less height than width
  for (const height of [640, 300]) {
    await phone(400, height);
    await sleep(150);
    assert.equal(await isTurned(), true, `${height}`);
    assert.equal((await boxOf("canvas")).height, height);
  }
});

test("a computer and a tablet are never turned", async () => {
  for (const [w, h, screen] of [[400, 800, { screenWidth: 1440, screenHeight: 900 }], [820, 1180, { screenWidth: 820, screenHeight: 1180 }], [375, 1000, { screenWidth: 768, screenHeight: 1024 }]]) {
    await large(w, h, screen);
    await open();
    assert.equal(await isTurned(), false);
    assert.equal((await boxOf("#turn")).width, 0);
  }
  // a computer with large letters has a screen as small as a phone's, but a mouse
  await ask("Emulation.setTouchEmulationEnabled", { enabled: false });
  try {
    await large(480, 500, { screenWidth: 960, screenHeight: 540, screenOrientation: { type: "portraitPrimary", angle: 0 } });
    await open();
    assert.equal(await isTurned(), false);
    assert.equal((await boxOf("#turn")).width, 0);
  } finally { await ask("Emulation.setTouchEmulationEnabled", { enabled: true }); }
});

test("turned, a tap in each corner is meant there", async () => {
  await hold();
  for (const [x, y] of [[300, 60], [1880, 40], [40, 1040], [1600, 1040], [960, 540]]) {
    goggles.words = [];
    await sleep(400);
    await drag(at(x, y));
    assert.equal(goggles.words.length, 1, `${x},${y}`);
    near(goggles.words[0], x, y);
  }
  goggles.words = [];
  await sleep(400);
  await touch("touchStart", at(1500, 200));
  await sleep(600);
  await touch("touchEnd");
  await sleep(1000);
  assert.ok(goggles.words.length > 2 && goggles.words.every((w) => w.startsWith("ok@")), "held");
  near(goggles.words[0], 1500, 200);
});

test("turned, up and down are those of the picture", async () => {
  await hold();
  await drag(at(960, 800), at(960, 760), at(960, 660), at(960, 560));
  assert.ok(goggles.words.length >= 1 && names().every((n) => n === "down"), `${goggles.words}`);
  near(goggles.words[0], 960, 800);
  goggles.words = [];
  await drag(at(960, 300), at(960, 340), at(960, 440), at(960, 540));
  assert.ok(goggles.words.length >= 1 && names().every((n) => n === "up"), `${goggles.words}`);
  goggles.words = [];
  await drag(at(600, 540), at(700, 545), at(900, 560), at(1200, 560));
  assert.deepEqual(goggles.words, [], "sideways");
});

test("turned, the keys are at the right for whoever holds it across, and nothing is lost of the picture", async () => {
  for (const [w, h] of [[390, 844], [393, 695], [375, 553]]) {
    await hold(w, h);
    await run(`document.getElementById("keys").click()`);
    const all = await boxesOf(), c = await boxOf("canvas"), a = await boxOf("#arrow"), t = await boxOf("#turn");
    assert.ok(all.every((b) => b.width >= 43 && b.height >= 44 && b.left >= 0 && b.right <= w && b.top >= c.bottom - 1 && b.bottom <= h), `${w} x ${h}: ${JSON.stringify(all)}`);
    assert.ok(all.every((b, i) => !i || b.right <= all[i - 1].left), "from the top of the turned picture down");
    if (h === 844) assert.ok(c.height * 9 / 16 >= 390, "as large as before");
    assert.ok(a.right <= w && a.right > w - 60 && a.top >= 0 && a.top < 40, "top left");
    assert.ok(t.width > 0 && (t.top >= a.bottom || t.right <= a.left), "beside the arrow");
    for (const b of [all[0], all[5]]) {
      goggles.words = [];
      await drag(middle(b));
      assert.deepEqual(names(), [b.key]);
    }
  }
});

test("turned, the picture and the keys are clear of a notch, and a tap is meant where it is", async () => {
  await ask("Emulation.setSafeAreaInsetsOverride", { insets: { left: 0, right: 0, top: 59, bottom: 34 } });
  try {
    await hold(393, 852);
    await run(`document.getElementById("keys").click()`);
    const c = await boxOf("canvas"), all = await boxesOf();
    assert.ok(c.top >= 59 && all.every((b) => b.top >= c.bottom - 1 && b.bottom <= 852 - 34), JSON.stringify([c, all[0]]));
    const scale = Math.min(c.height / 1920, c.width / 1080), top = c.top + (c.height - 1920 * scale) / 2, right = c.right - (c.width - 1080 * scale) / 2;
    goggles.words = [];
    await sleep(400);
    await drag([right - 240 * scale, top + 480 * scale]);
    near(goggles.words[0], 480, 240);
  } finally { await ask("Emulation.setSafeAreaInsetsOverride", { insets: { left: 0, right: 0, bottom: 0, top: 0 } }); }
});

test("the upright picture is chosen, with the keys below, and remembered", async () => {
  await hold(390, 664);
  await run(`document.getElementById("keys").click(); document.getElementById("turn").click()`);
  await sleep(150);
  const isUpright = async () => {
    assert.equal(await isTurned(), false);
    const [c, p] = [await boxOf("canvas"), await boxOf("#pad")];
    assert.ok(p.width > 0 && c.width === 390 && (c.height + 390 * 9 / 16) / 2 <= p.top, "the keys are below the picture");
  };
  await isUpright();
  goggles.words = [];
  const c = await boxOf("canvas");
  await drag([195, c.height / 2]);
  near(goggles.words[0], 960, 540);
  await open();
  await isUpright();
  await phone(844, 390);
  await sleep(150);
  await phone(390, 664);
  await sleep(150);
  await isUpright();
  await run(`document.getElementById("turn").click()`);
  await sleep(150);
  assert.equal(await isTurned(), true);
  assert.equal(await isSeen(), true);
  await open();
  assert.equal(await isTurned(), true);
});

// ---- the video, as an iPhone has it ----

/** Before the page's own programs. */
async function withBrowser(source, then) {
  const { identifier } = await ask("Page.addScriptToEvaluateOnNewDocument", { source });
  Object.assign(goggles, { runs: true, asked: [], words: [] });
  try { await then(); } finally { await ask("Page.removeScriptToEvaluateOnNewDocument", { identifier }); }
}
const IPHONE = `self.made = []; { const Real = self.MediaSource; delete self.MediaSource;
  self.ManagedMediaSource = class extends Real { constructor() { super(); self.made.push("managed"); } }; }`;
const isFilm = () => run(`!document.querySelector("video").hidden`);

test("an iPhone gets the video, and it is pressed and scrolled like the small pictures", async () => {
  await withBrowser(IPHONE, async () => {
    await hold();
    await sleep(700);
    assert.deepEqual([goggles.asked.at(-1), await isFilm(), await run("made.length")], ["/screen/film", true, 1]);
    assert.equal(await run(`document.querySelector("video").disableRemotePlayback`), true, "else it never opens there");
    const [v, c] = [await boxOf("video"), await boxOf("canvas")];
    assert.deepEqual(v, c);
    for (const [x, y] of [[1500, 200], [300, 900]]) {
      goggles.words = [];
      await sleep(400);
      await drag(at(x, y));
      near(goggles.words[0], x, y);
      assert.ok(goggles.words[0].endsWith(",100"), "with the page of the video");
    }
    goggles.words = [];
    await drag(at(960, 800), at(960, 760), at(960, 660), at(960, 560));
    assert.ok(goggles.words.length && names().every((n) => n === "down"), `${goggles.words}`);
    await sleep(4000);
    assert.equal(goggles.asked.at(-1), "/screen/film", "it stays");
  });
});

test("where the video does not start, the small pictures come", async () => {
  for (const no of [`HTMLMediaElement.prototype.play = () => Promise.reject(new Error("low power"));`, `URL.createObjectURL = () => "blob:nothing";`,
    `SourceBuffer.prototype.appendBuffer = () => {}; Object.defineProperty(HTMLMediaElement.prototype, "paused", { get: () => false });`]) {
    await withBrowser(IPHONE + no, async () => {
      await open();
      assert.equal(goggles.asked[0], "/screen/film");
      await sleep(7000);
      assert.equal(goggles.asked.at(-1), "/screen/live");
      assert.deepEqual([await isFilm(), await run(`document.body.classList.contains("live")`), await run(`document.getElementById("why").hidden`)], [false, true, true]);
    });
  }
});

test("an older iPhone asks for the small pictures, a computer for the video as before", async () => {
  await withBrowser("delete self.MediaSource;", async () => {
    await open();
    assert.deepEqual(goggles.asked, ["/screen/live"]);
  });
  await withBrowser(`self.made = []; self.ManagedMediaSource = class { constructor() { self.made.push("managed"); } static isTypeSupported() { return true; } };`, async () => {
    await open();
    await sleep(700);
    assert.deepEqual([goggles.asked[0], await isFilm(), await run("made.length")], ["/screen/film", true, 0]);
  });
});

test("the feed alone on a press, where a click means nothing, and the page says why there is no video", async () => {
  await withBrowser("", async () => {
    await hold();
    await sleep(700);
    const press = () => run(`document.getElementById("feed").click()`), last = () => goggles.asked.at(-1);
    await press();
    await sleep(700);
    assert.deepEqual([last(), await isFilm(), await run(`document.getElementById("feed").ariaPressed`)], ["/screen/feed", true, "true"]);
    goggles.words = [];
    await drag(at(1500, 200));
    assert.deepEqual(goggles.words.filter((w) => w.includes("@")), []);
    await press();
    await sleep(700);
    assert.equal(last(), "/screen/film");
    await drag(at(1500, 200));
    assert.ok(goggles.words.some((w) => w.includes("@")), `${goggles.words}`);
    const note = () => run(`document.getElementById("small").hidden || document.getElementById("small").textContent`);
    goggles.watcher.write(record("W", "Paused: high temperature"));
    await sleep(200);
    assert.equal(await note(), "Paused: high temperature");
    goggles.watcher.write(record("W", ""));
    await sleep(200);
    assert.equal(await note(), true);
  });
});

test("a button says which page it is for, and hears when that one has gone", async () => {
  await tapKey("ArrowDown");
  assert.deepEqual(goggles.words, ["down#100"]);
  goggles.first = 200;
  await tapKey("Enter");
  assert.deepEqual([goggles.words[1], await run(`document.getElementById("late").textContent`), await run(`document.getElementById("late").hidden`)], ["ok#100", "Page changed", false]);
  // held on, it stays the word that it was
  Object.assign(goggles, { first: 0, words: [] });
  await ask("Input.dispatchKeyEvent", { type: "keyDown", key: "ArrowUp", code: "ArrowUp" });
  shows(300);
  await sleep(700);
  await ask("Input.dispatchKeyEvent", { type: "keyUp", key: "ArrowUp", code: "ArrowUp" });
  assert.ok(goggles.words.length > 1 && goggles.words.every((w) => w === "up#100"), `${goggles.words}`);
});
async function tapKey(key) {
  for (const type of ["keyDown", "keyUp"]) await ask("Input.dispatchKeyEvent", { type, key, code: key });
  await sleep(200);
}

/** What is held, each time that it changed, without the page that it was for. */
const changes = () => goggles.heard.map((h) => h.said.split("#")[0]).filter((said, i, all) => said !== (all[i - 1] ?? ""));
const stroke = (type, key) => ask("Input.dispatchKeyEvent", { type, key, code: key });
async function tap(key) { await stroke("keyDown", key); await stroke("keyUp", key); }

test("a press goes out at once, and letting go does not wait for the answer", async () => {
  Object.assign(goggles, { slow: 500, slowAll: true, heard: [] });
  await sleep(1200);
  goggles.heard = [];
  await tap("ArrowRight");
  await sleep(150);
  assert.deepEqual(changes(), ["right", ""]);
});

test("quick presses are all heard, once and in order, also when the answers are slow", async () => {
  Object.assign(goggles, { slow: 200, slowAll: true, heard: [], most: 0 });
  const all = ["ArrowRight", "ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp", "ArrowUp"];
  for (const key of all) await tap(key);
  await sleep(1500);
  assert.deepEqual(changes(), all.flatMap((key) => [key.slice(5).toLowerCase(), ""]));
  assert.ok(goggles.most <= 4, `${goggles.most} at the same time`);
});

test("a word that is overtaken or lost comes with the next one", async () => {
  goggles.heard = [];
  goggles.slows = [120, 0, 60, 0];
  await tap("ArrowRight");
  await tap("ArrowDown");
  await sleep(500);
  assert.deepEqual(changes(), ["right", "", "down", ""]);
  goggles.heard = [];
  goggles.loses = 1;
  await stroke("keyDown", "ArrowLeft");
  await sleep(60);
  await stroke("keyUp", "ArrowLeft");
  await sleep(300);
  assert.deepEqual(changes(), ["left", ""]);
});

test("one request that breaks off ends no press, neither the newer ones nor what is held", async () => {
  await sleep(1100);
  goggles.heard = [];
  goggles.breaks = 1;
  await stroke("keyDown", "ArrowDown");
  await sleep(700);
  await stroke("keyUp", "ArrowDown");
  await sleep(200);
  assert.deepEqual(changes(), ["down", ""]);
  // the older one of two
  Object.assign(goggles, { heard: [], loses: 1, slows: [600] });
  await stroke("keyDown", "ArrowUp");
  await sleep(50);
  await stroke("keyUp", "ArrowUp");
  await tap("ArrowLeft");
  await sleep(1200);
  assert.deepEqual(changes(), ["up", "", "left", ""]);
});

test("when nothing comes through it says so, and no press is done much later", async () => {
  // the browser tries some of them twice by itself
  goggles.breaks = 8;
  goggles.heard = [];
  await tap("ArrowRight");
  await sleep(300);
  assert.equal(await run(`document.getElementById("off").textContent`), "Goggles not responding");
  goggles.breaks = 0;
  await sleep(1500);
  assert.equal(await run(`document.getElementById("off").hidden`), true);
  assert.deepEqual(changes(), []);
});

test("a held key is said again and again, and its end once", async () => {
  goggles.heard = [];
  await stroke("keyDown", "ArrowDown");
  await sleep(900);
  await stroke("keyUp", "ArrowDown");
  await sleep(200);
  assert.deepEqual(changes(), ["down", ""]);
  const held = goggles.heard.filter((h) => h.said === "down#100");
  assert.ok(held.length >= 4 && held.length <= 7, `${held.length}`);
  assert.ok(held.every((h, i) => !i || h.at - held[i - 1].at < 400), "more often than the goggles need it");
});

test("an answer that was overtaken does not count", async () => {
  goggles.off = "Drone armed";
  await sleep(1200);
  assert.equal(await run(`document.getElementById("off").hidden`), false);
  goggles.heard = [];
  await tap("ArrowRight");
  await sleep(100);
  assert.deepEqual(changes(), [], "nothing is pressed");
});

test("an answer that is overtaken by a newer one says nothing", async () => {
  goggles.says = [{ wait: 400, off: "Drone armed" }, { wait: 0, off: "" }];
  await tap("ArrowRight");
  await sleep(550);
  assert.equal(await run(`document.getElementById("off").hidden`), true);
});

test("a press that finds no free line for too long is not done", async () => {
  goggles.slows = [1500, 1500, 1500, 1500];
  goggles.heard = [];
  for (const key of ["ArrowRight", "ArrowDown", "ArrowLeft"]) await tap(key);
  await sleep(2200);
  assert.deepEqual(changes(), ["right", "", "down", ""]);
});

test("after a press that got no answer nothing is pressed, until the goggles answer again", async () => {
  await sleep(100);
  // OK would do what Down was to lead away from
  goggles.slows = [1500, 1500, 1500, 1500];
  goggles.heard = [];
  await tap("ArrowDown");
  await sleep(1050);
  await tap("Enter");
  assert.equal(await run(`document.getElementById("off").textContent`), "Goggles not responding");
  await sleep(900);
  assert.deepEqual(changes(), ["down", ""]);
  assert.equal(await run(`document.getElementById("off").hidden`), true);
  await tap("Enter");
  await sleep(100);
  assert.deepEqual(changes(), ["down", "", "ok", ""]);
});

test("a held key is said again with the time when that began", async () => {
  await sleep(100);
  goggles.heard = [];
  await stroke("keyDown", "ArrowDown");
  await sleep(900);
  await stroke("keyUp", "ArrowDown");
  await sleep(100);
  const all = goggles.heard.filter((h) => h.said.split("#")[0] === "down").map((h) => h.pressed);
  assert.ok(all.length >= 4 && Math.max(...all) - Math.min(...all) < 60, `${all.map((at) => at - all[0])}`);
});

test("a key whose press came late is not held on", async () => {
  goggles.heard = [];
  goggles.says = [{ wait: 300, off: "", late: true }];
  await stroke("keyDown", "ArrowDown");
  await sleep(1500);
  assert.deepEqual(changes(), ["down", ""]);
  assert.equal(await run(`document.querySelector("#pad .down") === null`), true);
  await stroke("keyUp", "ArrowDown");
});

test("while the page is renewed nothing is pressed, nor before the new clock is known", async () => {
  await run(`Object.defineProperty(document, "fullscreenElement", { get: () => document.body })`);
  Object.assign(goggles, { token: "2", ahead: 0, slowPage: 500, slows: [600, 600, 600, 600], heard: [] });
  await tap("ArrowRight");
  await sleep(200);
  await tap("ArrowDown");
  await sleep(500);
  await tap("ArrowLeft");
  await sleep(900);
  assert.ok(goggles.slows.length < 4, "it asked with the new one");
  assert.deepEqual(changes(), []);
});

test("what was pressed before the goggles started again is not pressed after it", async () => {
  await run(`Object.defineProperty(document, "fullscreenElement", { get: () => document.body }); self.isSame = true`);
  await sleep(100);
  Object.assign(goggles, { token: "2", ahead: 0, heard: [] });
  await tap("ArrowRight");
  await stroke("keyDown", "ArrowDown");
  await sleep(1300);
  await stroke("keyUp", "ArrowDown");
  assert.deepEqual(changes(), []);
  assert.equal(await run("self.isSame"), true, "the page was loaded again");
  const now = Date.now();
  await tap("ArrowLeft");
  await sleep(100);
  assert.deepEqual(changes(), ["left", ""]);
  assert.ok(Math.abs(goggles.heard.find((h) => h.said.split("#")[0] === "left").pressed - now) < 100);
});

test("a row that was lost is not scrolled later", async () => {
  await sleep(100);
  goggles.heard = [];
  goggles.loses = 1;
  await wheel(100);
  await sleep(700);
  assert.equal(goggles.loses, 0);
  assert.ok(goggles.heard.length > 0, "it goes on asking");
  assert.deepEqual(goggles.words, []);
});

test("each press says when it was, by the goggles' clock, however long it is on its way", async () => {
  goggles.heard = [];
  goggles.loses = 1;
  const now = Date.now() + goggles.ahead;
  await stroke("keyDown", "ArrowLeft");
  await sleep(500);
  await stroke("keyUp", "ArrowLeft");
  await sleep(100);
  const press = goggles.heard.find((h) => h.said === "left#100");
  assert.ok(press.at - now + goggles.ahead > 150, "it came late");
  assert.ok(press.pressed > now - 60 && press.pressed < now + 100, `${press.pressed - now}`);
  // the goggles have started again
  goggles.ahead = 0;
  await sleep(1200);
  goggles.heard = [];
  const then = Date.now();
  await tap("ArrowRight");
  await sleep(100);
  assert.ok(Math.abs(goggles.heard.find((h) => h.said === "right#100").pressed - then) < 100);
});

test("nothing is pressed before the goggles have said how late it is there", async () => {
  goggles.says = [{ wait: 700, off: "" }];
  await open();
  goggles.heard = [];
  await tap("ArrowRight");
  await sleep(100);
  assert.deepEqual(changes(), []);
  await sleep(600);
  await tap("ArrowRight");
  await sleep(100);
  assert.deepEqual(changes(), ["right", ""]);
});

/** A strip of what lies over the picture: red and solid at the left, half as strong in the middle, and nothing at the right. */
async function panel(top) {
  const url = await run(`(() => {
    const c = Object.assign(document.createElement("canvas"), { width: 960, height: 96 }), pen = c.getContext("2d");
    pen.fillStyle = "#000"; pen.fillRect(0, 0, 960, 96);
    pen.fillStyle = "#f00"; pen.fillRect(0, 0, 320, 48); pen.fillStyle = "#800000"; pen.fillRect(320, 0, 320, 48);
    pen.fillStyle = "#fff"; pen.fillRect(0, 48, 320, 48); pen.fillStyle = "#808080"; pen.fillRect(320, 48, 320, 48);
    return c.toDataURL("image/jpeg", 0.95);
  })()`);
  return record("O", Buffer.concat([rowOf(top), Buffer.from(url.split(",")[1], "base64")]));
}
const rowOf = (top) => Buffer.from(Uint16Array.from([960, 540, top]).buffer);
const colourAt = (x, y) => run(`[...document.getElementById("panels").getContext("2d").getImageData(${x}, ${y}, 1, 1).data].join()`).then((c) => c.split(",").map(Number));
const alike = (got, wanted) => got.every((n, i) => Math.abs(n - wanted[i]) <= 12);

test("what lies over the picture has its opacity, and goes again", async () => {
  goggles.watcher.write(await panel(48));
  await sleep(200);
  for (const [x, y, wanted] of [[100, 70, [255, 0, 0, 255]], [480, 70, [255, 0, 0, 128]], [800, 70, [0, 0, 0, 0]], [100, 20, [0, 0, 0, 0]]]) {
    const got = await colourAt(x, y);
    assert.ok(alike(got, wanted), `${x}, ${y}: ${got}`);
  }
  goggles.watcher.write(record("O", rowOf(48)));
  await sleep(100);
  assert.deepEqual(await colourAt(100, 70), [0, 0, 0, 0]);
});

test("over the receiver's video the panels are seen and clicked", async () => {
  const size = (kind) => record("S", Buffer.from([64, 0, 64, 0, kind]));
  let ms = 0;
  const timer = setInterval(() => goggles.watcher.write(video(ms += 33)), 33);
  try {
    goggles.watcher.write(size(2));
    goggles.watcher.write(await panel(0));
    shows(7);
    await sleep(900);
    assert.equal(await run(`document.querySelector("video").hidden`), false);
    assert.ok(alike(await colourAt(100, 20), [255, 0, 0, 255]));
    goggles.words = [];
    await ask("Input.dispatchMouseEvent", { type: "mousePressed", x: 100, y: 100, button: "left", clickCount: 1 });
    await ask("Input.dispatchMouseEvent", { type: "mouseReleased", x: 100, y: 100, button: "left", clickCount: 1 });
    await sleep(300);
    assert.match(goggles.words[0] ?? "", /^ok@\d+,\d+,7$/);
    // the receiver's picture alone, or the whole view: nothing is left over it
    goggles.watcher.write(size(1));
    await sleep(300);
    assert.deepEqual(await colourAt(100, 20), [0, 0, 0, 0]);
  } finally { clearInterval(timer); }
});

test("panels and a page that come before the first small picture stay, and are clicked", async () => {
  const size = record("S", Buffer.from([64, 0, 64, 0, 2])), click = async () => {
    goggles.words = [];
    for (const type of ["mousePressed", "mouseReleased"]) await ask("Input.dispatchMouseEvent", { type, x: 100, y: 100, button: "left", clickCount: 1 });
    await sleep(300);
    return goggles.words[0] ?? "";
  };
  let ms = 0;
  const plays = async () => { for (let i = 0; i < 30; i++) { goggles.watcher.write(video(ms += 33)); await sleep(30); } };
  goggles.watcher.write(size);
  goggles.watcher.write(await panel(0));
  shows(7);
  await plays();
  goggles.watcher.write(await panel(48));
  shows(8);
  goggles.watcher.write(record("P", PICTURE));
  await sleep(200);
  assert.ok(alike(await colourAt(100, 70), [255, 0, 0, 255]), "the panel is there");
  assert.match(await click(), /^ok@\d+,\d+,8$/);
  // the number from before the connection was lost does not count on the next one
  goggles.watcher.write(size);
  shows(9);
  await plays();
  goggles.isDark = true;
  goggles.isMute = true;
  goggles.watcher.destroy();
  await sleep(2600);
  goggles.watcher.write(record("P", PICTURE));
  await sleep(200);
  assert.doesNotMatch(await click(), /,9$/);
  goggles.isMute = false;
});

test("without the video, and without the goggles, no panels are left", async () => {
  const size = record("S", Buffer.from([64, 0, 64, 0, 2])), solid = [255, 0, 0, 255], nothing = [0, 0, 0, 0];
  let ms = 0;
  const start = async () => {
    goggles.watcher.write(size);
    goggles.watcher.write(await panel(0));
    shows(7);
    for (let i = 0; i < 30; i++) { goggles.watcher.write(video(ms += 33)); await sleep(30); }
    assert.ok(alike(await colourAt(100, 20), solid));
  };
  // the video stops: small pictures come, and new panels after them
  await start();
  goggles.watcher.write(record("P", PICTURE));
  await sleep(200);
  assert.deepEqual(await colourAt(100, 20), nothing);
  goggles.watcher.write(await panel(0));
  await sleep(200);
  assert.ok(alike(await colourAt(100, 20), solid));
  // the connection is lost
  goggles.watcher.destroy();
  await sleep(300);
  assert.deepEqual(await colourAt(100, 20), nothing);
});
