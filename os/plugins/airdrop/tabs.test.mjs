// The bar with the tabs at every width, for the user and for a guest, in a real browser without a window: node --test os/plugins/airdrop/tabs.test.mjs
// CHROME: where it is. STILLS: a folder for pictures of the bar
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const bytes = (name) => readFileSync(new URL(`src/${name}`, import.meta.url)), file = (name) => bytes(name).toString();
/** Home's own colours and sizes. */
const theme = readFileSync(new URL("../../../rust/home/src/theme.rs", import.meta.url), "utf8");
const of = (name) => new RegExp(`const ${name.toUpperCase()}: \\w+ = (\\w+);`).exec(theme)[1];
const look = [
  ...["back", "tile", "lit", "edge", "text", "dim", "accent", "warn", "bad"].map((name) => `--${name}:#${of(name).replace("_", "").slice(-6)};`),
  ...["row", "gap", "radius", "pad", "apart", "letters", "small", "title"].map((name) => `--${name}:${of(name)}px;`),
].join("");
const WORDS = ["Recordings", "Screen", "Watch", "Streaming", "Settings", "Logs", "Mac app"], PATHS = ["/", "/screen", "/watch", "/streaming", "/settings", "/logs", "/mac-app"];
/** As page.rs makes it (head, with_login, screen). */
function page(path, isGuest, name) {
  const buttons = ["feed", "keys", "full"].map((id) => `<button id="${id}" data-icon="${id === "keys" ? "buttons" : id}" title="${id}"></button>`).join("");
  let tabs = file("tabs.html").replace(`href="${path}"`, `$& aria-current="page"`);
  if (isGuest) tabs = tabs.replace("</nav>", `${file("log-in.html")}</nav>`);
  if (path === "/screen") tabs = tabs.replace("</nav></header>", `</nav>${buttons}</header>`);
  return `${file("head.html").replace("@theme@", look)}${tabs}`.replaceAll("@name@", name) +
    `<main>${path === "/screen" ? "<canvas></canvas><script>document.body.classList.add('open')</script>" : `<h1>${WORDS[PATHS.indexOf(path)]}</h1>`}<script src="/icons.js"></script></main></body></html>`;
}
const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://a");
  if (/\.(woff2|js)$/.test(url.pathname)) return res.setHeader("Content-Type", url.pathname.endsWith("js") ? "text/javascript" : "font/woff2").end(bytes(url.pathname.slice(1)));
  res.setHeader("Content-Type", "text/html").end(page(url.pathname, url.searchParams.has("guest"), url.searchParams.get("name") ?? "Goggles"));
});

const folder = mkdtempSync(join(tmpdir(), "tabs-test-"));
let chrome, socket, number = 0;
const waiting = new Map();
const ask = (method, params = {}) => new Promise((resolve, reject) => {
  waiting.set(++number, { resolve, reject });
  socket.send(JSON.stringify({ id: number, method, params }));
});
const run = async (expression) => {
  const { result, exceptionDetails } = await ask("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
  return result.value;
};
let loaded = () => {};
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
    const { id, method, result, error } = JSON.parse(data), asked = waiting.get(id);
    if (method === "Page.loadEventFired") loaded();
    waiting.delete(id);
    if (error) asked?.reject(new Error(error.message)); else asked?.resolve(result);
  });
  await ask("Page.enable");
});
after(async () => {
  socket?.close();
  if (chrome?.kill()) await new Promise((done) => chrome.once("exit", done));
  server.closeAllConnections();
  server.close();
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
});

/** Every tab: its place, its picture's and its word's, with the word's own letters. */
const SEEN = `(async () => {
  await document.fonts.ready;
  const box = (e) => { const r = e.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height }; };
  const nav = document.querySelector(".tabs nav");
  return { nav: box(nav), room: nav.clientWidth, needs: nav.scrollWidth, wide: document.documentElement.scrollWidth, tabs: [...nav.children].map((a) => {
    const word = a.querySelector("span"), letters = document.createRange();
    letters.selectNodeContents(word);
    return { to: a.getAttribute("href"), title: a.title, word: word.textContent, isOn: a.hasAttribute("aria-current"), line: getComputedStyle(a, "::before").height, box: box(a), picture: box(a.querySelector("svg")), isQuiet: a.querySelector("svg").getAttribute("aria-hidden") === "true", isShown: word.clientWidth > 1, span: box(word), letters: box(letters) };
  }) };
})()`;
async function open(path, { width, isPhone = false, isGuest = false, name = "Goggles" }) {
  await ask("Emulation.setDeviceMetricsOverride", { width, height: 700, deviceScaleFactor: 2, mobile: isPhone });
  await ask("Emulation.setTouchEmulationEnabled", { enabled: isPhone });
  const done = new Promise((resolve) => { loaded = resolve; });
  await ask("Page.navigate", { url: `http://127.0.0.1:${server.address().port}${path}?name=${encodeURIComponent(name)}${isGuest ? "&guest" : ""}` });
  await done;
  return run(SEEN);
}
const inside = (a, b) => a.x >= b.x - 0.5 && a.y >= b.y - 0.5 && a.x + a.w <= b.x + b.w + 0.5 && a.y + a.h <= b.y + b.h + 0.5;
const same = (all) => Math.max(...all) - Math.min(...all) < 0.1;

const PHONES = [320, 344, 360, 375, 390, 412, 430], WINDOWS = [320, 400, 480, 560, 640, 700, 759, 761, 820, 900, 960, 1024, 1100, 1200, 1280, 1440, 1920];
for (const isGuest of [false, true]) {
  test(`nothing wraps, is cut or lies over another at any width, ${isGuest ? "a guest" : "the user"}`, async () => {
    for (const [widths, isPhone] of [[PHONES, true], [[667, 740, 844, 932], true], [WINDOWS, false]]) for (const width of widths) for (const [path, name] of [["/", "Goggles"], ["/settings", "A long name of goggles that nobody can read"], ["/screen", "Goggles"]]) {
      const seen = await open(path, { width, isPhone, isGuest, name }), where = `${path} ${width} ${isPhone ? "phone" : "window"}`;
      assert.deepEqual(seen.tabs.map((t) => t.word), isGuest ? [...WORDS, "Log in"] : WORDS);
      assert.ok(seen.needs <= seen.room, `${where}: ${seen.needs} of ${seen.room}`);
      assert.ok(seen.wide <= width, where);
      assert.ok(seen.tabs.every((t) => t.isQuiet && t.title === t.word), where);
      for (const part of ["y", "w", "h"]) assert.ok(same(seen.tabs.map((t) => t.picture[part])), `${where}: the pictures' ${part}`);
      assert.ok(same(seen.tabs.map((t) => t.box.y)) && same(seen.tabs.map((t) => t.span.y)), `${where}: one line`);
      assert.ok(new Set(seen.tabs.map((t) => t.isShown)).size === 1, `${where}: all words or none`);
      seen.tabs.forEach((t, i) => {
        assert.ok(inside(t.box, seen.nav) && inside(t.picture, t.box), `${where}: ${t.word}`);
        if (i) assert.ok(t.box.x >= seen.tabs[i - 1].box.x + seen.tabs[i - 1].box.w - 0.5, `${where}: ${t.word} over the one before`);
        if (isPhone) assert.ok(t.box.h >= 44 && t.box.w >= 28, `${where}: ${t.word} is small, ${t.box.w}`);
        if (!t.isShown) return;
        assert.ok(inside(t.letters, t.box) && t.letters.h < 30, `${where}: the word ${t.word}`);
        assert.ok(t.letters.x >= t.picture.x + t.picture.w || t.letters.y >= t.picture.y + t.picture.h - 2, `${where}: ${t.word} over its picture`);
        assert.ok(t.letters.y + t.letters.h <= t.box.y + t.box.h - 3.5, `${where}: ${t.word} on its line`);
      });
    }
  });
}

test("nothing jumps from tab to tab, and the chosen one has its line", async () => {
  for (const [width, isPhone] of [[320, true], [390, true], [844, true], [700, false], [1000, false], [1440, false]]) {
    const places = [];
    for (const path of PATHS.filter((p) => p !== "/screen")) {
      const { tabs } = await open(path, { width, isPhone });
      assert.deepEqual(tabs.filter((t) => t.isOn).map((t) => [t.to, t.line]), [[path, "3px"]]);
      places.push(JSON.stringify(tabs.map((t) => [t.box, t.picture, t.span.x])));
    }
    assert.equal(new Set(places).size, 1, `${width}`);
  }
});

test("words where there is room for them, and a name for screen readers always", async () => {
  const shows = async (width, more) => (await open("/", { width, ...more })).tabs.every((t) => t.isShown);
  assert.deepEqual([await shows(1280), await shows(700), await shows(390, { isPhone: true }), await shows(320, { isPhone: true })], [true, true, true, false]);
  await ask("Accessibility.enable");
  for (const width of [1280, 390, 320]) {
    await open("/", { width, isPhone: width < 700, isGuest: true });
    const { nodes } = await ask("Accessibility.getFullAXTree");
    const links = nodes.filter((n) => n.role?.value === "link").map((n) => n.name.value);
    assert.deepEqual(links.filter((l) => l !== "Murmuration"), [...WORDS, "Log in"], `${width}`);
  }
});

test("pictures of the bar", { skip: !process.env.STILLS }, async () => {
  for (const [what, path, more] of [["wide", "/", { width: 1280 }], ["wide-streaming", "/streaming", { width: 1280 }], ["wide-guest", "/", { width: 1280, isGuest: true }], ["narrow", "/", { width: 820 }], ["narrower", "/", { width: 600 }], ["phone", "/", { width: 390, isPhone: true }], ["phone-guest", "/", { width: 390, isPhone: true, isGuest: true }], ["phone-small", "/", { width: 320, isPhone: true }], ["screen", "/screen", { width: 1100 }]]) {
    await open(path, more);
    const { data } = await ask("Page.captureScreenshot", { clip: { x: 0, y: 0, width: more.width, height: 150, scale: 1 } });
    writeFileSync(join(process.env.STILLS, `${what}.png`), Buffer.from(data, "base64"));
  }
});
