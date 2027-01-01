// A hidden browser: try.mjs [mac|phone|tall] STEP,STEP...   A step is a button (up, down, left, right, ok, back), hold:<button>:<ms>, touch:<selector>, wait:<ms>,
// shot:<name>, web:<path>, js:<expression, % for a comma>, fps, or fps:moving, where each round has a picture. On the picture, in the goggles' pixels: click:<x>:<y>, right:<x>:<y>, tap:<x>:<y>, long:<x>:<y>,
// wheel:<x>:<y>:<rows>, drag:<x>:<y>:<pixels up>, back-button. moves:<ms> or stands:<ms>: whether the picture changes meanwhile. motion:less or motion:any. later:<ms>: the page's clock. press:<selector>: a click on the web page. After it: new or same (whether Home's page is another one, or its rows moved), is:<expression>,
// and before that say:<what it is about>. soft:begin, soft:end:<panels>: whether in each picture between them a receiver's test picture is soft below
// Home's panels, and sharp beside them and without them, and whether so many panels were seen.
// SPEED: 1, or what speed.mjs says of a slower computer: the limits of the frame rate are then that computer's, and what waits for it waits longer.
// PAGE: out/index.html. Pictures go to shots/. Ends with 1 when something is wrong. SPDX-License-Identifier: AGPL-3.0-or-later
import { spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL("../", import.meta.url)), profile = `${here}profile-${process.pid}`;
const [device = "mac", steps = "wait:1500,shot:first,fps"] = process.argv.slice(2);
const [width, height, scale, mobile, slow] = { mac: [1440, 860, 1, false, 1], phone: [844, 390, 3, true, 4], tall: [390, 844, 3, true, 4] }[device];
const CODES = { up: "ArrowUp", down: "ArrowDown", left: "ArrowLeft", right: "ArrowRight", ok: "Enter", back: "Escape" };
const page = process.env.PAGE ?? "out/index.html";
const speed = Number(process.env.SPEED ?? 1);
if (!(speed >= 0.25 && speed <= 1)) throw new Error(`SPEED is ${process.env.SPEED}, not 0.25 to 1`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

mkdirSync(`${here}shots`, { recursive: true });
const chrome = spawn(process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--mute-audio", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
setTimeout(() => { process.stdout.write(`WRONG ${device}: not done in time\n`); chrome.kill(); process.exit(1); }, 100_000 / speed).unref();
const address = await new Promise((r) => { let s = ""; chrome.stderr.on("data", (d) => { s += d; const m = s.match(/ws:\/\/\S+/); if (m) r(m[0]); }); });
const socket = new WebSocket(address);
await new Promise((r) => { socket.onopen = r; });
const waiting = new Map(), said = [];
let id = 0;
socket.onmessage = ({ data }) => {
  const m = JSON.parse(data);
  if (m.id) { waiting.get(m.id)?.(m.result ?? m.error); waiting.delete(m.id); }
  else if (m.method === "Runtime.exceptionThrown") said.push(`EXCEPTION ${m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text}`);
  else if (m.method === "Runtime.consoleAPICalled") said.push(`${m.params.type}: ${m.params.args.map((a) => a.value ?? a.description).join(" ")}`);
  else if (m.method === "Network.requestWillBeSent" && !/^(data|blob|about):/.test(m.params.request.url) && m.params.request.url !== `file://${here}${page}`) said.push(`NETWORK ${m.params.request.url}`);
};
const send = (method, params = {}, sessionId) => new Promise((r) => { waiting.set(++id, r); socket.send(JSON.stringify({ id, method, params, sessionId })); });
try {
  const { targetId } = await send("Target.createTarget", { url: "about:blank" }), { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const c = (method, params) => send(method, params, sessionId);
  const js = async (expression) => { const r = await c("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }); return r.result?.value ?? r.exceptionDetails?.exception?.description; };
  for (const domain of ["Runtime", "Network", "Page"]) await c(`${domain}.enable`);
  await c("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: scale, mobile, screenWidth: width, screenHeight: height,
    screenOrientation: width > height ? { type: "landscapePrimary", angle: 90 } : { type: "portraitPrimary", angle: 0 } });
  await c("Emulation.setTouchEmulationEnabled", { enabled: mobile });
  await c("Emulation.setCPUThrottlingRate", { rate: slow });
  await c("Page.navigate", { url: `file://${here}${page}` });
  const key = (type, name) => c("Input.dispatchKeyEvent", { type, key: CODES[name], code: CODES[name] });
  // where that is on the browser's page: as screen.js counts, the other way round
  const spot = (x, y) => js(`(() => { const f = document.getElementById("page"), o = f.getBoundingClientRect(), d = f.contentDocument, c = d.querySelector("canvas"), w = c.offsetWidth, h = c.offsetHeight;
    const s = Math.min(w / 1920, h / 1080), a = (w - 1920 * s) / 2 + ${x} * s, b = (h - 1080 * s) / 2 + ${y} * s;
    return d.body.classList.contains("turned") ? [o.x + d.documentElement.clientWidth - b, o.y + a, s, 1] : [o.x + a, o.y + b, s, 0]; })()`);
  const mouse = (type, x, y, more) => c("Input.dispatchMouseEvent", { type, x, y, ...more });
  const finger = (type, ...at) => c("Input.dispatchTouchEvent", { type, touchPoints: at.length ? [{ x: at[0], y: at[1] }] : [] });
  const number = () => js('goggles.world.read("run/home/shown")');
  // a sum over what Home shows, for moves and stands
  const seen = () => js(`(() => { const d = document.getElementById("page").contentDocument.querySelector("canvas"), p = d.getContext("2d").getImageData(0, 0, 1920, 1080).data; let s = 0; for (let i = 0; i < p.length; i += 4) s = (s * 31 + p[i] + p[i + 1] * 7 + p[i + 2] * 13) | 0; return s; })()`);
  const pictures = () => js("goggles.measured.pictures");
  /** In the page: looks at each new picture where two bars of the test picture meet (c/page.c, test_picture), in rows beside each other.
   *  A panel is where 60 pixels to the left the bar has another colour than its own */
  function looksAtEdges() {
    const BARS = [0xbfbfbf, 0xbfbf00, 0x00bfbf, 0x00bf00, 0xbf00bf, 0xbf0000, 0x0000bf, 0x101010].map((c) => [c >> 16, (c >> 8) & 255, c & 255]);
    const { site, M, world } = goggles, show = site.show, seen = window.edges = { pictures: 0, panels: [], sharp: 0, changed: 0, soft: 0, still: 0 };
    const apart = (a, b) => Math.max(...a.map((n, i) => Math.abs(n - b[i])));
    const middle = (all) => all.sort((a, b) => a - b)[all.length >> 1];
    let before = 0, last = "";
    seen.end = () => { site.show = show; return seen; };
    site.show = (at) => {
      show(at);
      if (!at) return;
      seen.pictures++;
      const px = (x, y) => { const i = at + (y * 1920 + x) * 4; return [M.HEAPU8[i], M.HEAPU8[i + 1], M.HEAPU8[i + 2]]; };
      // Home takes its word back a moment before its panel goes: then the one before counts
      const word = world.read("run/radio/behind") || last, [x, y, w, h] = ["x", "y", "w", "h"].map((k) => Number(word.match(new RegExp(`^${k}=(.*)$`, "m"))?.[1] ?? NaN));
      last = word;
      if (word && !seen.panels.includes(`${x},${y},${w},${h}`)) seen.panels.push(`${x},${y},${w},${h}`);
      for (let bar = 1; bar < 8; bar++) {
        const edge = bar * 240, bare = apart(BARS[bar - 1], BARS[bar]), isBelow = edge - 80 > x && edge + 80 < x + w;
        const isBare = (row) => apart(px(edge - 60, row), BARS[bar - 1]) === 0 && apart(px(edge - 1, row), px(edge, row)) === bare;
        const rows = Array.from({ length: 125 }, (_, i) => 110 + i * 4), within = rows.filter((row) => row > y + 30 && row < y + h - 30), beside = rows.filter((row) => row < y || row > y + h);
        // no panel, or none here: the bare picture
        if (!word || edge + 80 < x || edge - 80 > x + w) { seen.changed += Number(!rows.every(isBare)); continue; }
        if (isBelow && !beside.every(isBare)) seen.changed++;
        // it has gone, or is not there yet
        if (!isBelow || !within.length || within.every(isBare)) continue;
        // over a few pixels, as a button's thin edge may lie just there: of a soft one a quarter is between them
        seen[middle(within.map((row) => apart(px(edge - 4, row), px(edge + 3, row)))) > bare * 0.45 ? "sharp" : "soft"]++;
      }
      // the line that goes through the greys, below a panel: whether what is soft goes with it
      if (word && y + h > 900) { const now = Array.from({ length: 200 }, (_, i) => px(Math.round(x + 40 + i * (w - 80) / 200), Math.min(y + h - 20, 1010))[0]).join(); seen.still += Number(now === before); before = now; }
    };
  }
  let was = "", done = 0, about = "";
  const wrong = (text) => said.push(`WRONG ${text}`);
  for (const step of steps.split(",")) {
    if (step !== "new" && step !== "same") was = await number();
    const [what, a, b, d] = step.split(":");
    done++;
    if (what === "click" || (what === "right" && a)) {
      const [x, y] = await spot(a, b), button = what === "click" ? "left" : "right";
      await mouse("mouseMoved", x, y);
      await mouse("mousePressed", x, y, { button, clickCount: 1 });
      await sleep(40);
      await mouse("mouseReleased", x, y, { button, clickCount: 1 });
      await sleep(what === "click" ? 500 : 1300);
    } else if (what === "tap" || what === "long") {
      const [x, y] = await spot(a, b);
      await finger("touchStart", x, y);
      await sleep(what === "tap" ? 60 : 700);
      await finger("touchEnd");
      await sleep(what === "tap" ? 500 : 1300);
    } else if (what === "wheel") {
      const [x, y] = await spot(a, b);
      for (let i = 0; i < Math.abs(d); i++) { await mouse("mouseWheel", x, y, { deltaX: 0, deltaY: Math.sign(d) * 100 }); await sleep(120); }
      await sleep(400);
    } else if (what === "drag") {   // slowly: a finger draws the page along
      const [x, y, s, turned] = await spot(a, b), far = d * s;
      await finger("touchStart", x, y);
      for (let i = 1; i <= 12; i++) { await sleep(40); await finger("touchMove", ...(turned ? [x + far * i / 12, y] : [x, y - far * i / 12])); }
      await finger("touchEnd");
      await sleep(500);
    } else if (what === "back-button") {
      const [x, y] = await js(`(() => { const f = document.getElementById("page"), o = f.getBoundingClientRect(), r = f.contentDocument.getElementById("back").getBoundingClientRect(); return [o.x + r.x + r.width / 2, o.y + r.y + r.height / 2, r.width]; })()`);
      if (mobile) { await finger("touchStart", x, y); await sleep(60); await finger("touchEnd"); }
      else { await mouse("mouseMoved", x, y); await mouse("mousePressed", x, y, { button: "left", clickCount: 1 }); await sleep(40); await mouse("mouseReleased", x, y, { button: "left", clickCount: 1 }); }
      await sleep(500);
    } else if (what === "new" || what === "same") {
      if ((was === await number()) !== (what === "same")) wrong(`${device}, step ${done}, ${steps.split(",")[done - 2]}: ${what === "new" ? "Home's page is still the same" : "Home has another page"}`);
    } else if (what === "is") {
      const code = step.slice(3).replaceAll("%", ","), got = await js(code);
      if (got !== true) wrong(`${device}, step ${done}, ${about || code}: ${JSON.stringify(got)}`);
      about = "";
    } else if (what === "moves" || what === "stands") {
      const look = async () => { const from = [await seen(), await pictures()]; await sleep(Number(a ?? 700)); return [...from, await seen(), await pictures()]; };
      let [one, before, two, after] = await look();
      // Home itself has something new every few seconds, a time or a level: then once more. What flies is never still twice
      if (what === "stands" && (one !== two || after !== before)) [one, before, two, after] = await look();
      if ((one !== two) !== (what === "moves") || (what === "stands" && after !== before)) wrong(`${device}, step ${done}, ${about || what}: ${after - before} new pictures, ${one === two ? "all the same" : "another one"}`);
      about = "";
    } else if (what === "press") {   // a real click on an element of the web page: press:.clip button
      const [x, y] = await js(`(() => { const f = document.getElementById("page"), o = f.getBoundingClientRect(), e = f.contentDocument.querySelector("${a}"); w = f.contentWindow, far = e.getBoundingClientRect(); if (far.bottom > w.innerHeight || far.top < 0) w.scrollBy(0, far.top - w.innerHeight / 2); const r = e.getBoundingClientRect(); return [o.x + r.x + r.width / 2, o.y + r.y + r.height / 2]; })()`);
      await mouse("mouseMoved", x, y);
      await mouse("mousePressed", x, y, { button: "left", clickCount: 1 });
      await mouse("mouseReleased", x, y, { button: "left", clickCount: 1 });
      await sleep(500);
    } else if (what === "later") {   // the page's clock goes on by so much at once
      await js(`(() => { const now = performance.now.bind(performance); performance.now = () => now() + ${Number(a)}; })()`);
      await sleep(600);
    } else if (what === "motion") {   // as the computer's own setting: motion:less or motion:any
      await c("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: a === "less" ? "reduce" : "no-preference" }] });
      await sleep(300);
    } else if (what === "soft") {
      if (a === "begin") { await js(`(${looksAtEdges})()`); continue; }
      const got = JSON.parse(await js("JSON.stringify(window.edges.end())"));
      process.stdout.write(`${device}: ${about}: ${got.pictures} pictures, panels ${got.panels.join(" ")}, edges soft ${got.soft}, sharp ${got.sharp}, changed beside them ${got.changed}, as before ${got.still}\n`);
      if (got.sharp || got.changed || !got.soft || got.panels.length < Number(b) || got.still > got.pictures / 2) wrong(`${device}, step ${done}, ${about || "soft"}: ${JSON.stringify(got)}`);
      about = "";
    } else if (what === "say") {
      about = a;
    } else if (what === "wait") await sleep(Number(a) / speed);
    else if (what === "shot") writeFileSync(`${here}shots/${device}-${a}.png`, Buffer.from((await c("Page.captureScreenshot", { format: "png" })).data, "base64"));
    else if (what === "hold") { await key("keyDown", a); await sleep(Number(b)); await key("keyUp", a); await sleep(300); }
    else if (what === "touch") {   // the middle of an element: touch:#ok
      const [x, y] = await js(`(() => { const r = document.querySelector("${a}").getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
      await c("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
      await sleep(80);
      await c("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      await sleep(350);
    } else if (what === "web") { await js(`goggles.choose("web", "${a}")`); await sleep(1500); }
    else if (what === "js") { const code = step.slice(3).replaceAll("%", ","); process.stdout.write(`${code}: ${JSON.stringify(await js(code))}\n`); }
    else if (what === "fps") {
      const one = () => js("({ ...goggles.measured, at: performance.now(), memory: goggles.M.HEAPU8.length })");
      let from = await one();
      await sleep(3000);
      let is = await one();
      // something else may have had the computer: once more
      if (is.rounds - from.rounds < 150) { from = is; await sleep(3000); is = await one(); }
      const s = (is.at - from.at) / 1000, rounds = is.rounds - from.rounds, pictures = is.pictures - from.pictures;
      // every second picture of a display is 30 a second, 29 when the 3 seconds end between two
      const least = device === "mac" ? 50 : 29, slowest = Math.min(rounds, a === "moving" ? pictures : rounds) / s;
      // a computer of half the speed has every second one of them in time. And what one takes, counted for the full speed, stays in its time
      const ours = least / Math.ceil(0.9 / speed), takes = ((is.round_ms - from.round_ms) / rounds + (is.picture_ms - from.picture_ms) / (a === "moving" ? pictures : rounds)) * speed;
      if (slowest < ours) wrong(`${device}, step ${done}, frame rate: ${slowest.toFixed(1)} a second, not ${ours.toFixed(1)}`);
      if (speed < 1 && !(takes <= 1000 / least)) wrong(`${device}, step ${done}, a picture takes ${takes.toFixed(1)} ms at full speed, not ${(1000 / least).toFixed(1)}`);
      process.stdout.write(`${device}: ${(rounds / s).toFixed(1)} rounds/s, ${(pictures / s).toFixed(1)} pictures/s, round ${((is.round_ms - from.round_ms) / rounds).toFixed(2)} ms, picture ${((is.picture_ms - from.picture_ms) / (pictures || 1)).toFixed(2)} ms, longest ${is.longest_ms.toFixed(0)} ms, first after ${is.first_ms.toFixed(0)} ms, memory ${is.memory / 2 ** 20} MiB\n`);
    } else { await key("keyDown", what); await sleep(60); await key("keyUp", what); await sleep(260); }
  }
} finally {
  chrome.kill();
  await sleep(500);
  rmSync(profile, { recursive: true, force: true });
}
process.stdout.write(`${[...new Set(said)].slice(0, 60).join("\n")}\n`);
process.exit(said.some((s) => /^(EXCEPTION|NETWORK|WRONG|error)/.test(s)) ? 1 : 0);
