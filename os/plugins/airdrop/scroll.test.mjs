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
const page = `${file("head.html")}<div class="tabs">${button("keys")}${button("full")}</div>${button("arrow")}${button("turn")}<main><p class="note" id="why"></p>
<canvas width="960" height="540"></canvas><video muted playsinline disableremoteplayback hidden></video>${file("pad.html").replace("@token@", "1")}
${["icons", "film", "screen"].map((name) => `<script src="/${name}.js"></script>`).join("")}</main></body></html>`;

/** What the page has asked for, and what Home says to it. */
const goggles = { words: [], off: "", first: 0, slow: 0, watcher: null, isDark: false, asked: [], runs: false };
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
  if (req.url === "/screen") return res.setHeader("Content-Type", "text/html").end(page);
  if (req.url.endsWith(".js")) return res.setHeader("Content-Type", "text/javascript").end(file(req.url.slice(1)));
  if (req.url === "/screen/film" || req.url === "/screen/live") {
    goggles.watcher = res;
    goggles.asked.push(req.url);
    res.write(record("T", ""));
    if (goggles.runs && req.url === "/screen/film") {
      let ms = 0;
      res.write(video(ms));
      const timer = setInterval(() => res.write(video(ms += 33)), 33);
      res.once("close", () => clearInterval(timer));
      return shows(100);
    }
    if (!goggles.isDark) res.write(record("P", PICTURE));
    return shows(100);
  }
  if (req.url !== "/settings/ask") return res.writeHead(404).end();
  let body = "";
  for await (const part of req) body += part;
  const word = body.split("\n")[4];
  if (word) {
    goggles.words.push(word);
    await sleep(goggles.slow);
  }
  const point = word.split("@")[1]?.split(",");
  res.end(JSON.stringify({ why: "", home: { off: goggles.off, ...(point && Number(point[2]) < goggles.first ? { late: true } : {}) } }));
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
  Object.assign(goggles, { words: [], off: "", first: 0, slow: 0, watcher: null, isDark: false, asked: [], runs: false });
  // a row is 41 points high
  await large(960, 540);
  await ask("Emulation.setPageScaleFactor", { pageScaleFactor: 1 });
  await open();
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
const names = () => goggles.words.map((w) => w.split("@")[0]);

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

// ---- Back over the picture ----

const BACK = `document.getElementById("back")`;
const place = () => run(`(({ left, top, right, bottom, width, height }) => ({ left, top, right, bottom, width, height }))(${BACK}.getBoundingClientRect())`);
const isSeen = async () => (await place()).width > 0;

test("Back is pressed and held as on the pad, and never what is below", async () => {
  const b = await place(), at = [b.left + b.width / 2, b.top + b.height / 2];
  assert.ok(b.width >= 44 && b.height >= 44);
  assert.equal(await run(`${BACK}.getAttribute("aria-label")`), "Back");
  await drag(at);
  assert.deepEqual(goggles.words, ["back"]);
  goggles.words = [];
  await mouse("mousePressed", ...at);
  await sleep(700);
  await mouse("mouseReleased", ...at);
  await sleep(100);
  assert.ok(goggles.words.length >= 3 && goggles.words.every((w) => w === "back"), "held");
  const { length } = goggles.words;
  await sleep(400);
  assert.equal(goggles.words.length, length, "let go");
  // Enter is still the goggles'
  assert.equal(await run("document.activeElement === document.body"), true);
  // a finger that goes on over the picture, and the wheel on it
  goggles.words = [];
  await drag(at, [at[0] - 60, at[1] - 60], [400, 200], [400, 100]);
  await ask("Input.dispatchMouseEvent", { type: "mouseWheel", x: at[0], y: at[1], deltaX: 0, deltaY: 300 });
  await sleep(200);
  assert.ok(goggles.words.length && goggles.words.every((w) => w === "back"), `${goggles.words}`);
});

test("Back is there while it counts, and only one", async () => {
  goggles.isDark = true;
  await open();
  assert.equal(await isSeen(), false, "no picture so far");
  goggles.watcher.write(record("P", PICTURE));
  await sleep(100);
  assert.equal(await isSeen(), true);
  await run(`document.getElementById("keys").click()`);
  assert.equal(await isSeen(), false, "the pad has one");
  await run(`document.getElementById("keys").click()`);
  assert.equal(await isSeen(), true);
  // with the tabs open it is pressed, too
  await run(`document.getElementById("arrow").click()`);
  const b = await place();
  await drag([b.left + 22, b.top + 22]);
  assert.deepEqual(goggles.words, ["back"]);
  goggles.watcher.write(record("T", "Screen not available"));
  await sleep(100);
  assert.equal(await isSeen(), false, "no picture");
  goggles.watcher.write(record("T", ""));
  await sleep(100);
  assert.equal(await isSeen(), true);
  for (const off of ["Remote control off", "drone connected"]) {
    goggles.off = off;
    await sleep(1200);
    assert.equal(await isSeen(), false, off);
  }
});

test("Back is beside the picture where there is room", async () => {
  for (const [w, h] of [[390, 844], [844, 390], [1440, 960], [1024, 768], [667, 375], [1920, 1080]]) {
    await large(w, h);
    await sleep(150);
    const b = await place(), scale = Math.min(w / 1920, h / 1080);
    const [side, above] = [(w - 1920 * scale) / 2, (h - 1080 * scale) / 2];
    assert.ok(b.right <= w && b.bottom <= h && b.right > w - 70 && b.bottom > h - 80, `${w} x ${h}`);
    if (side >= 44) assert.ok(b.left >= w - side, `${w} x ${h}`);
    else if (above >= 44) assert.ok(b.top >= h - above, `${w} x ${h}`);
    else assert.ok(b.left >= w - side - 45 && Math.abs(b.bottom - (h - above - 54 * scale)) < 1, `${w} x ${h}`);
  }
});

// ---- a phone held upright ----

const isTurned = () => run(`document.body.classList.contains("turned")`);
const boxOf = (what) => run(`(({ left, top, right, bottom, width, height }) => ({ left, top, right, bottom, width, height }))(document.querySelector("${what}").getBoundingClientRect())`);
/** A phone of 400 x 720: the picture is 1280 x 720 thirds of the goggles' across, and fills 711 x 400 of it. */
async function hold(width = 400, height = 720) {
  await phone(width, height);
  await run("localStorage.clear()");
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

test("without the buttons, the upright picture does not open them for later", async () => {
  await hold();
  // as it is while remote control is off
  await run(`document.getElementById("keys").hidden = true; document.getElementById("turn").click()`);
  assert.equal(await isTurned(), false);
  assert.equal(await run(`document.getElementById("pad").hidden`), true);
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

test("turned, Back and the arrow are in the picture's corners", async () => {
  for (const [w, h] of [[400, 720], [390, 844], [375, 553]]) {
    await hold(w, h);
    const [b, a, t] = [await boxOf("#back"), await boxOf("#arrow"), await boxOf("#turn")];
    assert.ok(b.left >= 0 && b.left < 60 && b.bottom <= h && b.bottom > h - 70, "bottom right");
    assert.ok(a.right <= w && a.right > w - 60 && a.top >= 0 && a.top < 40, "top left");
    assert.ok(t.width > 0 && (t.top >= a.bottom || t.right <= a.left), "beside the arrow");
    goggles.words = [];
    await drag([b.left + 22, b.top + 22]);
    assert.deepEqual(goggles.words, ["back"]);
  }
});

test("the upright picture is chosen, with the buttons below, and remembered", async () => {
  await hold(390, 664);
  await run(`document.getElementById("turn").click()`);
  await sleep(150);
  const isUpright = async () => {
    assert.equal(await isTurned(), false);
    const [c, p] = [await boxOf("canvas"), await boxOf("#pad")];
    assert.ok(p.width > 0 && (c.height + 390 * 9 / 16) / 2 <= p.top, "the buttons are below the picture");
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
  assert.equal((await boxOf("#pad")).width, 0, "no room for the buttons");
  assert.equal(await isSeen(), true, "so Back is there");
  await run(`document.getElementById("arrow").click()`);
  await sleep(300);
  assert.ok((await boxOf("#pad")).width > 0);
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
