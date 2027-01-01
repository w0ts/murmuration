// Settings in a real browser without a window, on goggles that are made up: node --test os/plugins/airdrop/settings.test.mjs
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
const page = `${file("head.html")}${file("tabs.html")}<main><nav id="sections"></nav><section id="home" data-token="1"></section>
${["icons", "home"].map((name) => `<script src="/${name}.js"></script>`).join("")}</main></body></html>`;

const row = (id, label, more) => ({ id, label, value: "", ...more });
/** As Home says it (rust/home/src/web.rs). */
const PAGES = {
  "0/0": { title: "My drones", rows: [row(1, "Made up", { go: "10/0" })] },
  "10/0": { title: "Made up", mark: "ab12", rows: [
    row(1, "Name", { value: "Made up", most: 20, text: "Made up" }),
    row(2, "Receiver", { value: "Analog", turn: 1, choices: ["Analog", "fpvOS"] }),
    row(3, "Move to top", { press: "Move" }),
    row(4, "Restart", { press: "Restart", ask: "Connection may close" }),
    row(5, "Password", { value: "Set", most: 63, secret: "", sure: 1 }),
    row(6, "Auto-start", { value: "On", turn: 1 }),
    row(7, "Pair radio", { press: "Pair", off: "Log in to change" }),
    row(8, "Order", { value: "1 of 2", turn: 1 }),
  ] },
  "30/0": { title: "Display", rows: [
    row(14, "Blur", { value: "50 %", turn: 1, now: 50, min: 0, max: 100, step: 10 }),
    row(15, "Pair", { press: "Pair", off: "Receiver on" }),
  ] },
  "20/1": { title: "Another one", rows: [row(1, "Made up too", { value: "On", turn: 1 })] },
};
/** Of a log: level, time, who, text, UTC. */
const LINES = [0, 1, 2].map((level) => [level, "13:42:00", "home", "made up", "2026-12-27 13:42:00"]);
/** What the page has asked for, and where a change leads. */
const goggles = { asked: [], times: [], why: "", beside: false, leads: null };

const server = http.createServer(async (req, res) => {
  if (req.url.endsWith(".js")) return res.setHeader("Content-Type", "text/javascript").end(file(req.url.slice(1)));
  if (req.url !== "/settings/ask") return res.setHeader("Content-Type", "text/html").end(page);
  let body = "";
  for await (const part of req) body += part;
  const [typed, ...words] = body.split("\n"), isKept = words[0] === "kept" && words.shift();
  const password = isKept ? `${typed} kept` : typed, [what, place = "0", at = "0", ...more] = words;
  let here = `${place}/${at.split(".")[0]}`;
  if (!["page", "first", "clips"].includes(what)) {
    goggles.asked.push([password, what, `${place}/${at}`, ...more].join("|"));
    if (goggles.wrong) return res.writeHead(409).end("Wrong password");
    if (goggles.leads?.leave) return res.end(JSON.stringify({ why: "", home: goggles.leads }));
    here = goggles.leads ?? here;
  }
  if (what === "slide") {
    goggles.times.push(Date.now());
    const [blur] = PAGES["30/0"].rows, now = Number(more.at(-1));
    Object.assign(blur, { now, value: `${now} %` });
  }
  if (what === "log") return res.end(JSON.stringify({ why: "", home: { logs: ["All"], names: ["home"], levels: ["Everything"], all: ["All"], file: 0, lines: LINES } }));
  const sections = [{ name: "My drones", go: "0/0" }, { name: "Another one", go: "20/1", color: "#00aa00" },
    { name: "Waits", go: "21/0", color: "#ffaa00", sign: "Warning" }, { name: "Broken", go: "22/0", color: "#ff0000", sign: "Fault" }];
  res.end(JSON.stringify({ why: goggles.why, beside: goggles.beside, home: { sections, beside: goggles.beside, here, note: "", said: "", ...(PAGES[here] ?? { title: "", rows: [] }) } }));
});

const folder = mkdtempSync(join(tmpdir(), "settings-test-"));
let chrome, socket, number = 0;
const waiting = new Map();
const ask = (method, params = {}) => new Promise((resolve, reject) => {
  waiting.set(++number, { resolve, reject });
  socket.send(JSON.stringify({ id: number, method, params }));
});
const run = async (expression) => {
  const { result, exceptionDetails } = await ask("Runtime.evaluate", { expression, returnByValue: true });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
  return result.value;
};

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
});
after(async () => {
  socket?.close();
  if (chrome?.kill()) await new Promise((done) => chrome.once("exit", done));
  server.closeAllConnections();
  server.close();
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
});

const url = (path) => `http://127.0.0.1:${server.address().port}${path}`;
async function until(expression) {
  for (let i = 0; i < 100; i++) {
    if (await run(expression)) return;
    await sleep(50);
  }
  assert.fail(`never: ${expression}`);
}
beforeEach(async () => {
  Object.assign(goggles, { asked: [], times: [], why: "", beside: false, leads: null });
  await ask("Page.navigate", { url: "about:blank" });
  await until(`location.href === "about:blank"`);
  await ask("Page.navigate", { url: url("/settings#10/0") });
  await until(`document.querySelectorAll(".row").length === 8`);
});
const rowOf = (label) => `[...document.querySelectorAll(".row")].find((r) => r.querySelector("b").textContent === ${JSON.stringify(label)})`;
const click = (label) => run(`${rowOf(label)}.querySelector("button").click()`);
const answer = async (word) => {
  await until(`!!document.querySelector("dialog")`);
  await run(`[...document.querySelectorAll("dialog button")].find((b) => b.textContent === "${word}").click()`);
  await sleep(200);
};
const write = async (text) => { await until(`!!document.querySelector("dialog input")`); await run(`document.querySelector("dialog input").value = ${JSON.stringify(text)}`); await answer("OK"); };

test("a press says which one it is about", async () => {
  await click("Move to top");
  await sleep(200);
  assert.deepEqual(goggles.asked, ["|ok|10/0.ab12|3|Move to top|"]);
});

test("one of a few is chosen at once, and a switch turns", async () => {
  await run(`{ const s = ${rowOf("Receiver")}.querySelector("select"); s.value = "fpvOS"; s.dispatchEvent(new Event("change")); }`);
  await sleep(200);
  await click("Auto-start");
  await click("Order");
  await sleep(200);
  assert.equal(goggles.asked[0], "|choose|10/0.ab12|2|Receiver|Analog|fpvOS");
  assert.equal(goggles.asked[1], "|left|10/0.ab12|6|Auto-start|On");
});

test("what ends the page is asked first", async () => {
  await click("Restart");
  await answer("Cancel");
  assert.deepEqual(goggles.asked, []);
  await click("Restart");
  await answer("OK");
  assert.deepEqual(goggles.asked, ["|ok|10/0.ab12|4|Restart|"], "and no password");
});

test("only the password wants the one before", async () => {
  await click("Name");
  await write("New");
  assert.deepEqual(goggles.asked.splice(0), ["|type|10/0.ab12|1|Name|Made up|New"]);
  await click("Password");
  await write("made up 2");
  await until(`document.querySelector("dialog h2")?.textContent === "Current password"`);
  await write("made up 1");
  assert.deepEqual(goggles.asked, ["made up 1|type|10/0.ab12|5|Password|Set|made up 2"]);
});

test("what is off says why", async () => {
  assert.equal(await run(`${rowOf("Pair radio")}.querySelector("button").disabled`), true);
  assert.equal(await run(`${rowOf("Pair radio")}.querySelector(".why").textContent`), "Log in to change");
  assert.equal(await run(`${rowOf("Move to top")}.querySelector("button").disabled`), false);
});

test("where Home says nothing of its rows nothing can be pressed", async () => {
  goggles.why = "Drone armed";
  await until(`document.querySelector(".note").textContent === "Read only: Drone armed"`);
  assert.equal(await run(`[...document.querySelectorAll(".row button, .row select")].every((b) => b.disabled)`), true);
});

test("with a drone no page is read only: who is logged in changes everything, a guest with the password", async () => {
  Object.assign(goggles, { why: "Drone armed", beside: true });
  await sleep(1500);
  await until(`document.querySelector(".note").hidden`);
  assert.equal(await run(`${rowOf("Move to top")}.querySelector("button").disabled`), false);
  await click("Move to top");
  await sleep(200);
  assert.deepEqual(goggles.asked.splice(0), ["|ok|10/0.ab12|3|Move to top|"]);
  const move = PAGES["10/0"].rows[2];
  move.sure = 1;
  try {
    // it is typed each time: no `once`. Without one nothing is asked of the goggles
    await until(`!(${rowOf("Move to top")}.querySelector("button").disabled)`);
    await sleep(3300);
    for (const word of ["made up 1", "", "made up 2"]) { await click("Move to top"); await write(word); }
    assert.deepEqual(goggles.asked, ["made up 1|ok|10/0.ab12|3|Move to top|", "made up 2|ok|10/0.ab12|3|Move to top|"]);
  } finally { delete move.sure; }
});

test("a page of before the login ended: the answer has the rows of a guest, and the next press asks", async () => {
  const move = PAGES["10/0"].rows[2];
  move.sure = 1;
  try {
    await click("Move to top");
    await sleep(200);
    await click("Move to top");
    await write("made up 1");
    assert.deepEqual(goggles.asked, ["|ok|10/0.ab12|3|Move to top|", "made up 1|ok|10/0.ab12|3|Move to top|"]);
  } finally { delete move.sure; }
});

const display = async () => { await run(`location.hash = "#30/0"`); await until(`document.querySelector("h1").textContent === "Display"`); };

test("beside a receiver only what is refused is locked, and says why", async () => {
  Object.assign(goggles, { why: "Receiver on", beside: true });
  await display();
  assert.equal(await run(`document.querySelector(".note").hidden`), true, "no page is read only");
  assert.equal(await run(`${rowOf("Blur")}.querySelector("input").disabled`), false);
  assert.equal(await run(`${rowOf("Pair")}.querySelector("button").disabled`), true);
  assert.equal(await run(`${rowOf("Pair")}.querySelector(".why").textContent`), "Receiver on");
  goggles.beside = false;
  await until(`${rowOf("Blur")}.querySelector("input").disabled`);
});

test("a slider says ten times a second at most where it is, and at last where it stays", async () => {
  await display();
  await run(`(async () => {
    const bar = ${rowOf("Blur")}.querySelector("input");
    for (let i = 0; i < 40; i++) { bar.value = i % 2 ? 60 : 70; bar.dispatchEvent(new Event("input")); await new Promise((done) => setTimeout(done, 20)); }
    bar.value = 90;
    bar.dispatchEvent(new Event("input"));
    bar.dispatchEvent(new Event("change"));
  })(); 0`);
  await until(`${rowOf("Blur")}.querySelector(".value").textContent === "90 %"`);
  await sleep(300);
  const gaps = goggles.times.slice(1).map((at, i) => at - goggles.times[i]);
  assert.ok(gaps.length > 3 && gaps.every((ms) => ms > 90), `${gaps}`);
  assert.equal(goggles.asked.at(-1).split("|").at(-1), "90");
});

test("a change leads to another page, and its address with it", async () => {
  goggles.leads = "20/1";
  await click("Move to top");
  await until(`location.hash === "#20/1" && document.querySelector("h1").textContent === "Another one"`);
  await sleep(1500);
  assert.equal(await run(`document.querySelector("h1").textContent`), "Another one", "and it stays there");
  goggles.leads = { leave: "/", said: "" };
  await click("Made up too");
  await until(`location.pathname === "/"`);
});

test("a guest types the password once: the slider comes with it, and a wrong one is not kept", async () => {
  const [blur, pair] = PAGES["30/0"].rows, last = { id: 16, label: "Sharpness", value: "3", turn: 1, sure: 1, once: 1 };
  Object.assign(blur, { now: 50, value: "50 %", sure: 1, once: 1 });
  PAGES["30/0"].rows = [blur, pair, last];
  await ask("Page.navigate", { url: url("/settings#30/0") });
  await until(`!!${rowOf("Blur")} && !document.querySelector("input[type=range]")`);
  goggles.wrong = true;
  await click("Sharpness");
  await write("made up 0");
  goggles.wrong = false;
  await click("Sharpness");
  await write("made up 1");
  await until(`!!document.querySelector("input[type=range]")`);
  await run(`{ const s = document.querySelector("input[type=range]"); for (const to of [60, 70, 80]) { s.value = to; s.dispatchEvent(new Event("input")); } s.dispatchEvent(new Event("change")); }`);
  await sleep(500);
  await click("Sharpness");
  await sleep(200);
  assert.equal(await run(`!!document.querySelector("dialog")`), false, "not asked again");
  assert.deepEqual(goggles.asked.map((a) => a.split("|")[0]), ["made up 0", "made up 1", ...goggles.asked.slice(2).map(() => "made up 1 kept")], goggles.asked.join(" "));
  assert.ok(goggles.asked.length >= 4 && goggles.asked.at(-2).endsWith("|80"), goggles.asked.join(" "));
  for (const one of [blur, last]) { delete one.sure; delete one.once; }
  PAGES["30/0"].rows = [blur, pair];
});

test("a warning and a fault are not told by their colour alone", async () => {
  await until(`document.querySelectorAll("#sections .dot").length === 3`);
  const dots = JSON.parse(await run(`JSON.stringify([...document.querySelectorAll("#sections .dot")].map((d) => [d.title, getComputedStyle(d).clipPath, d.offsetWidth]))`));
  assert.deepEqual(dots.map(([title]) => title), ["", "Warning", "Fault"]);
  assert.equal(dots[0][1], "none");
  assert.ok(dots.slice(1).every(([, shape, wide]) => shape.startsWith("polygon(") && wide > 0) && dots[1][1] !== dots[2][1], JSON.stringify(dots));
  await ask("Page.navigate", { url: url("/logs") });
  await until(`document.querySelectorAll(".log div").length === 3`);
  const said = JSON.parse(await run(`JSON.stringify([...document.querySelectorAll(".log span")].map((s) => s.textContent))`));
  assert.deepEqual(said, ["made up", "Warning: made up", "Error: made up"]);
  // and is found by that word
  await run(`{ const s = document.querySelector("input[type=search]"); s.value = "error"; s.dispatchEvent(new Event("input")); }`);
  assert.equal(await run(`document.querySelector(".log").textContent`), "13:42:00 homeError: made up");
  // and each line by who said it and its own first words, whatever its level
  await run(`{ const s = document.querySelector("input[type=search]"); s.value = "home made"; s.dispatchEvent(new Event("input")); }`);
  assert.equal(await run(`document.querySelectorAll(".log div").length`), 3);
});
