"use strict";
// Recordings, Settings and Logs. Every recording, section, row, name and choice comes from Home: none is written here but how each system opens a folder. A row of a kind that is not known
// here is shown with its name and value.
const root = document.getElementById("home"), token = root.dataset.token, logs = location.pathname === "/logs", clips = location.pathname === "/";
const sections = document.getElementById("sections");
const make = (kind, text, more) => Object.assign(document.createElement(kind), { textContent: text ?? "" }, more);
const put = (to, ...all) => { to.append(...all.filter(Boolean)); return to; };
const title = make("h1", clips ? "Recordings" : logs ? "Logs" : "Settings"), say = make("p", "", { className: "note", hidden: true }), main = make("div");
const back = make("a", "", { className: "back", hidden: clips || logs });
back.dataset.of = "back";
// at the bottom of the window: the help of the setting that was changed or tapped last
const foot = make("p", "", { className: "help" });
foot.setAttribute("aria-live", "polite");
root.append(back, title, say, main);
const tell = (text) => { say.textContent = text; say.hidden = !text; };

/** `isKept`: the password is one from a change before. The goggles do not take it for everything then. */
const ask = (words, password = "", isKept = false) => post("/settings/ask", [password, ...(password && isKept ? ["kept"] : []), ...words].join("\n"));
async function post(to, body, more) {
  const answer = await fetch(to, { method: "POST", headers: { "X-Goggles": token, ...more }, body, cache: "no-store" });
  if (answer.status === 403) location.replace("/");
  if (!answer.ok) throw new Error(answer.status === 409 ? await answer.text() : "Login required. Reload");
  return answer.json();
}
const trouble = (e) => tell(e instanceof TypeError ? "Goggles not reachable" : e.message);

// ---- a question with a field, in the page ----

function type(title, label, now, secret, most, note) {
  const box = make("dialog"), form = make("form", "", { method: "dialog" });
  const field = make("input", "", { type: secret ? "password" : "text", value: now, maxLength: most, autocomplete: "off" });
  field.setAttribute("aria-label", label);
  put(form, make("h2", title), note && make("p", note, { className: "dim" }), field, put(make("p"), make("button", "OK", { value: "ok" }), make("button", "Cancel", { value: "" })));
  document.body.append(put(box, form));
  box.showModal();
  return new Promise((done) => box.addEventListener("close", () => { box.remove(); done(box.returnValue === "ok" ? field.value : null); }));
}

/** A question without one. `true`: go on. */
async function sure(title, note) {
  const box = make("dialog"), form = make("form", "", { method: "dialog" });
  put(form, make("h2", title), make("p", note, { className: "dim" }), put(make("p"), make("button", "OK", { value: "ok" }), make("button", "Cancel", { value: "", autofocus: true })));
  document.body.append(put(box, form));
  box.showModal();
  return new Promise((done) => box.addEventListener("close", () => { box.remove(); done(box.returnValue === "ok"); }));
}

// ---- Settings ----

// as on the goggles within a second; slower while a receiver or a drone needs them
const SOON = 1000, LATER = 3000;
// `mark`: which drone, recording or service the page is about. Its number may be another one's by now
let busy = false, held = false, shown = "", at = "", mark = "", place = null, section = "", pause = SOON;
// of a warning: its answer has to bring it back. Another one comes each time the page is asked for
let word = "";

const here = () => [place[0], mark ? `${place[1]}.${mark}` : place[1]];

const current = (note) => type("Current password", "Current password", "", true, 63, note);

// The password that a guest gave, for his next plain settings (`once`): in this page only, and gone some time after the last one
const KEEPS = 5 * 60 * 1000;
let kept = "", forgets;
function keep(password) {
  clearTimeout(forgets);
  if (!kept !== !password) shown = "";                     // sliders come and go with it
  kept = password;
  if (password) forgets = setTimeout(() => keep(""), KEEPS);
}

async function change(what, row, text) {
  if (busy) return;
  // of the page as it was when the button was pressed
  const words = [what, ...here(), row.id, row.label, row.value];
  const more = text === undefined ? [word].filter(Boolean) : [text];
  const has = row.once ? kept : "";
  let password = has;
  if (row.sure && !password) {
    password = await current(row.ask);
    if (!password) return;
  } else if (row.ask && !await sure(row.label, row.ask)) return;
  if (busy) return;
  busy = true;
  try {
    const got = await ask([...words, ...more], password, Boolean(has));
    if (row.once) keep(password);
    if (clips) { shown = ""; await recordings(); if (got.home.said) tell(got.home.said); } else show(got);
  } catch (e) { if (row.once) keep(""); trouble(e); }
  busy = false;
}

// the goggles draw it as often
const SLIDES = 100;
/** A slider, by finger, mouse or arrow keys. While it moves the goggles hear of it ten times a second at most, always the newest place, and
 * the page is not drawn anew below the finger. */
function slider(row, value, locked) {
  const bar = make("input", "", { type: "range", min: row.min, max: row.max, step: row.step, value: row.now, disabled: locked });
  let is = row, last = null;
  const move = async () => {
    if (busy) return;                                      // the one that runs takes the newest place, too
    busy = true;
    const where = place, words = here();
    try {
      for (let sent = is.now; Number(bar.value) !== sent;) {
        if (last) await new Promise((done) => setTimeout(done, SLIDES));
        sent = Number(bar.value);
        last = await ask(["slide", ...words, is.id, is.label, is.value, sent], is.once ? kept : "", true);
        if (is.once) keep(kept);
        const now = last.home.rows?.find((r) => r.id === is.id && r.step);
        if (now?.now !== sent) break;                      // refused: it goes back when it is let go
        is = now;
        value.textContent = is.value;
        bar.setAttribute("aria-valuetext", is.value);
      }
    } catch (e) { last = null; if (is.once) keep(""); trouble(e); }
    busy = false;
    if (!held && place === where) { shown = ""; if (last) show(last); }
  };
  const let_go = () => { held = false; move(); };
  bar.dataset.of = `${row.id} slider`;
  bar.setAttribute("aria-label", row.label);
  bar.setAttribute("aria-valuetext", row.value);
  bar.addEventListener("input", () => { held = true; move(); });
  for (const event of ["change", "pointercancel", "blur"]) bar.addEventListener(event, () => held && let_go());
  return bar;
}

/** What is as clear as its word. */
const SIGNS = { "‹": "left", "›": "right", Edit: "edit" };

const press = (row, locked) => (text, label, what) => {
  const button = make("button", text, { disabled: locked }), sign = SIGNS[text];
  button.dataset.of = `${row.id} ${text}`;
  if (sign) icon(button, sign, label); else if (label) button.setAttribute("aria-label", label);
  button.addEventListener("click", what);
  return button;
};

// ---- the shared folder: opened where a browser may, copied everywhere ----

// iPads call themselves Macs
const system = (() => {
  const all = navigator.userAgent, mac = /Macintosh/.test(all), touch = navigator.maxTouchPoints > 1;
  if (/iPhone|iPad|iPod/.test(all) || (mac && touch)) return { help: "Files: ..., Connect to Server" };
  if (/Android/.test(all)) return { help: "File manager with SMB: address" };
  if (/Windows/.test(all)) return { help: "Explorer address bar", windows: true };
  return mac ? { help: "Finder: Go, Connect to Server", opens: true } : { help: "File manager address bar", opens: true };
})();
// over the cable only the page is there
const cable = "cable" in root.dataset;

// without https a browser has no other way than this one
function copy(text, button) {
  const field = make("textarea", text, { readOnly: true }), from = document.activeElement;
  document.body.append(field);
  field.focus();
  field.select();
  const done = document.execCommand("copy");
  field.remove();
  from?.focus();
  button.textContent = done ? "Copied" : "Copy blocked";
  setTimeout(() => icon(button, "copy"), 1500);
}

const is_folder = (text) => /^(smb:\/\/|\\\\)/.test(text), is_video = (text) => /^http:.*\.mp4$/.test(text);

function ways(path) {
  const button = icon(make("button", "", { type: "button" }), "copy", `Copy: ${path}`);
  button.dataset.of = `copy ${path}`;
  button.addEventListener("click", () => copy(path, button));
  return [system.opens && !cable && path.startsWith("smb:") && make("a", "Open", { className: "button", href: path }), button].filter(Boolean);
}

/** The name or number that this page was opened with is one that this computer finds. The login is asked for by the computer itself. */
function folder({ name, share, value, help, go }) {
  const settings = { className: "row", href: `/settings#${go}` };
  if (!share) return put(make("a", "", settings), make("b", name), make("small", help), make("span", `${value} ›`, { className: "value" }));
  if (cable) return put(make("div", "", { className: "row off" }), make("b", name), make("small"), make("span", "Wi-Fi only", { className: "value" }));
  const path = system.windows ? `\\\\${location.hostname}\\${share}` : `smb://${location.hostname}/${share}`;
  return put(make("div", "", { className: "row" }), make("b", name), make("small", system.help), ...side(make("span", path, { className: "value" }), ...ways(path)));
}

// a value and its buttons stay side by side, however narrow the page is
const side = (...all) => [put(make("span", "", { className: "side" }), ...all)];

/** All values at once. The page is not drawn anew below an open list. */
function choice(row, locked) {
  const s = make("select", "", { disabled: locked });
  s.dataset.of = `${row.id} choice`;
  s.setAttribute("aria-label", row.label);
  s.append(...row.choices.map((text) => make("option", text, { value: text, selected: text === row.value })));
  s.addEventListener("focus", () => { held = !drawing; });
  s.addEventListener("blur", () => { held = false; });
  s.addEventListener("change", async () => { held = false; await change("choose", row, s.value); s.value = row.value; });
  return s;
}

function controls(row, value, button, locked) {
  if (row.step && (!row.sure || (row.once && kept))) return side(value, slider(row, value, locked));
  if (row.turn && row.choices?.includes(row.value)) return side(choice(row, locked));
  if (row.turn) return side(button("‹", `${row.label}: previous`, () => change("left", row)), value, button("›", `${row.label}: next`, () => change("right", row)));
  if (row.press) return side(value, button(row.press, `${row.press}: ${row.label}`, () => change("ok", row)));
  if (row.most) return side(value, button("Edit", `Edit: ${row.label}`, async () => {
    const secret = row.secret !== undefined, name = row.title || (secret ? `New ${row.label.toLowerCase()}` : row.label), text = await type(name, name, secret ? "" : row.text, secret, row.most);
    if (text !== null) change("type", row, text);
  }));
  if (row.from) return side(...link_of(row, value));
  return is_folder(row.value) || is_video(row.value) ? side(value, ...ways(row.value)) : [value];
}

// Who has logged in gets the text that Home only calls "Set". It is asked for each time: another one is called the same
let links_now = {};

function link_of(row, value) {
  const button = icon(make("button", "", { type: "button", hidden: !links_now[row.from] }), "copy", `Copy: ${row.label}`);
  button.dataset.of = `copy ${row.id}`;
  button.addEventListener("click", () => copy(links_now[row.from], button));
  [value.dataset.from, value.textContent] = [row.from, links_now[row.from] || row.value];
  return [value, button];
}

async function fill_links() {
  const values = [...main.querySelectorAll("[data-from]")];
  const texts = await Promise.all(values.map(async (value) => {
    const answer = await fetch(value.dataset.from, { headers: { "X-Goggles": token }, cache: "no-store" });
    return answer.ok ? answer.text() : "";
  }));
  links_now = Object.fromEntries(values.map((value, i) => [value.dataset.from, texts[i]]));
  values.forEach((value, i) => {
    value.textContent = texts[i] || "Set";
    value.nextSibling.hidden = !texts[i];
  });
}

const part = (percent, color) => {
  if (percent === undefined) return null;
  const on = make("i");
  on.style.width = `${percent}%`;
  if (color) on.style.background = color;
  return put(make("span", "", { className: "bar" }), on);
};

const link = (go) => (go.startsWith("/") ? go : `#${go}`);

function line(row, locked) {
  const value = make("span", row.go ? row.value.replace("›", "").trim() : row.value, { className: "value" });
  if (row.color) value.style.color = row.color;
  if (row.go) value.append(" ›");
  const state = make("small", row.state);
  const is_locked = locked || Boolean(row.off), more = controls(row, value, press(row, is_locked), is_locked);
  const box = row.go ? make("a", "", { className: "row", href: link(row.go) }) : make("div", "", { className: "row" });
  if (row.go) box.dataset.of = `${row.id}`;
  box.dataset.row = row.id;
  if (row.color && !row.value) state.style.color = row.color;
  return put(box, make("b", row.label), state, row.off && make("small", row.off, { className: "why" }), ...more, part(row.part, row.color));
}

function tile({ label, value, side, color, part: percent }) {
  const now = make("b", value);
  if (color) now.style.color = color;
  return put(make("div", "", { className: "tile" }), make("small", label), make("small", side), now, part(percent, color));
}

/** At the left. In a narrow window they are the first page of Settings: with an address the list is hidden, and `back` leads there. */
function put_sections(home) {
  const was = sections.scrollTop;
  if (home.sections.some((s) => s.go === home.here)) section = home.here;
  sections.replaceChildren(...home.sections.map((s) => {
    const a = make("a", "", { href: link(s.go) }), text = make("span", s.name);
    [text.dataset.name, a.dataset.of] = [s.name, `section ${s.go}`];
    a.append(text);
    if (s.go === section) a.setAttribute("aria-current", "page");
    if (s.color) { const dot = make("span", "", { className: `dot ${(s.sign ?? "").toLowerCase()}`, title: s.sign ?? "" }); dot.style.background = s.color; a.append(dot); }
    return a;
  }));
  sections.scrollTop = was;
  // one level up: to the section, and from there, or when none is known, to the list
  const up = home.here !== section && home.sections.find((s) => s.go === section);
  back.href = up ? link(up.go) : "#";
  back.textContent = `‹ ${up ? up.name : "Settings"}`;
  back.classList.toggle("to-list", !up);
}

// ---- a drone's photo (photo.js) ----

const STAYS = 6000;
let problem = "", ends = 0;
/** Why a photo was not kept stays for a while: the page is asked for again each second. */
const no_photo = () => (Date.now() < ends ? problem : "");

/** A header takes no letters but those of English. */
const hex = (text) => [...new TextEncoder().encode(text)].map((b) => b.toString(16).padStart(2, "0")).join("");

async function send_photo(one) {
  const [where, words] = [place, here()], file = await choose_file(), pixels = file && await cut_out(file, one);
  if (!pixels) return;
  const password = one.sure ? await current() : "";
  if (one.sure && !password) return;
  [busy, ends] = [true, 0];
  tell("Uploading");
  let got;
  try { got = await post("/settings/photo", with_word(words[1], pixels), password && { "X-Password": hex(password) }); } finally { busy = false; }
  if (got.home.said) [problem, ends] = [got.home.said, Date.now() + STAYS];
  // another page may have been chosen meanwhile
  if (place === where) show(got); else await settings();
}

function drone(one, locked) {
  const button = make("button", one.picture ? "Change" : "Add", { type: "button", disabled: locked || Boolean(one.off) });
  button.dataset.of = "photo";
  button.setAttribute("aria-label", `${button.textContent} photo: ${one.name}`);
  button.addEventListener("click", () => send_photo(one).catch((e) => { trouble(e); [problem, ends] = [say.textContent, Date.now() + STAYS]; }));
  const picture = one.picture && put(make("span", "", { className: "own" }), make("img", "", { src: `/drone/${one.picture}`, alt: "" }));
  if (picture) picture.firstChild.addEventListener("error", () => picture.remove());
  return put(make("div", "", { className: "row drone" }), picture, put(make("div"), make("b", "Image file"), make("small", one.off || "JPEG, PNG, WebP")), button);
}

// ---- the help of one setting, at the bottom ----

let touched = "", all = [], drawing = false;
const help_of = (rows, id) => { const row = rows.find((r) => String(r.id) === id); return row?.help ? [row.label, row.help] : []; };

/** `id`: of the row; none: of no row. What it says already is not said again to who listens. */
function help(id = "") {
  touched = id;
  const [name, text] = help_of(all, id);
  if (foot.textContent !== (text ? `${name}: ${text}` : "")) foot.replaceChildren(...(text ? [make("b", name), `: ${text}`] : []));
}
// with a mouse before the press, too: a press changes at once
for (const event of ["pointerover", "click", "focusin"]) main.addEventListener(event, (e) => {
  const row = e.target.closest(".row")?.dataset.row;
  if (row && !drawing) help(row);
});

const lists = () => document.body.classList.toggle("list", !location.hash.slice(1));

function show({ why: reason, beside, home }) {
  if (home.leave) return location.assign(home.leave);
  if (!home.rows) return tell("Not available");
  // beside a receiver, and with a drone about, each row says itself what it needs
  const why = beside && home.beside ? "" : reason;
  pause = reason ? LATER : SOON;
  tell(home.said || no_photo() || (why && `Read only: ${why}`));
  const { word: fresh = "", ...rest } = home;
  word = fresh;
  const now = JSON.stringify([why, rest]);
  if (now === shown) return lists();
  shown = now;
  const focus = document.activeElement?.dataset?.of;
  if (home.here !== at) { scrollTo(0, 0); touched = ""; ends = 0; }
  // a change may lead to another page. The list of sections has no address
  if (location.hash.slice(1) && location.hash !== `#${home.here}`) history.replaceState(null, "", `#${home.here}`);
  [at, mark] = [home.here, home.mark || ""];
  place = at.split("/");
  put_sections(home);
  lists();
  const board = home.board && put(make("div", "", { className: "board" }), ...home.board.map(tile));
  title.textContent = home.title;
  main.replaceChildren(...[home.note && make("p", home.note, { className: "dim" }), board, home.photo && drone(home.photo, Boolean(why))].filter(Boolean), ...home.rows.map((row) => line(row, Boolean(why))));
  all = home.rows;
  drawing = true;                                          // the focus that comes back is no new touch
  if (focus) [...document.querySelectorAll("[data-of]")].find((b) => b.dataset.of === focus)?.focus();
  drawing = false;
  help(touched);
}

async function settings() {
  if (busy || held || document.hidden || document.querySelector("dialog")) return;
  const wanted = place;
  try { const got = await ask(wanted ? ["page", ...wanted] : ["first"]); if (wanted === place && !busy) { show(got); await fill_links(); } } catch (e) { trouble(e); }
}

async function again() { await settings(); setTimeout(again, pause); }

const turn = () => {
  const [page, at = "0"] = location.hash.slice(1).split("/");
  place = page ? [page, at] : null;
  help();
  if (!place) lists();                                     // it is there already
  return settings();
};

// ---- Recordings ----

const called = (one) => [one.who, one.time].filter(Boolean).join(", ");
const name = (file) => decodeURIComponent(file.split("/").pop());

function clip(one) {
  const no = player.no(one);
  const picture = put(make("button", "", { type: "button", className: one.picture ? "picture" : "picture none", disabled: Boolean(no), title: no || "Play" }),
    one.picture && make("img", "", { src: `/small/${one.picture}`, alt: "", loading: "lazy" }),
    make("i", one.size, { className: "size" }),
    one.favourite && make("i", "★", { className: "star", title: "Favourite" }),
    (one.long || one.bad) && make("i", one.long || one.bad, { className: one.bad ? "long warn" : "long" }));
  const files = one.files.map((file, i) => make("a", i ? name(file).split(".").pop() === "cells" ? `${i + 1}` : name(file).split(".").pop() : "",
    { className: "button", href: `/f/${file}`, download: name(file), title: name(file) }));
  icon(files[0], "download", `Download ${name(one.files[0])}`);
  picture.querySelector("img")?.addEventListener("error", (e) => { e.target.remove(); picture.classList.add("none"); });
  picture.setAttribute("aria-label", `Play ${called(one)}`);
  const play = icon(make("button", "", { type: "button", disabled: Boolean(no) }), "play", no || `Play ${called(one)}`);
  for (const b of [picture, play]) b.addEventListener("click", () => player.open(one.files[0]));
  return put(make("div", "", { className: "clip", title: one.about }), picture,
    put(make("p"), make("b", one.who), make("small", one.time)), put(make("p"), play, ...files, one.go && make("a", "More", { className: "button", href: `/settings#${one.go}` })),
    no && make("small", no, { className: "no" }));
}

let asks_at = 0;

async function recordings() {
  if (document.hidden) return;
  try {
    const { why, beside, home } = await ask(["clips"]);
    if (!home.days) return tell("Not available");
    tell(why && `Downloads: ${why}`);
    const now = JSON.stringify([why, home]);
    if (now !== shown) {
      shown = now;
      const days = home.days.flatMap((d) => [d.month && make("h2", d.month),
        put(make("section"), d.day && make("h3", d.day), put(make("div", "", { className: "clips" }), ...d.clips.map(clip)))]);
      main.className = why ? "paused" : "";
      place = home.at?.split("/");
      player.list(home.days.flatMap((d) => d.clips).map((c) => ({ name: called(c), files: c.files, no: player.no(c) })));
      main.replaceChildren(make("p", home.note, { className: "dim" }), ...(home.folder ? [folder(home.folder)] : []), ...(home.rows ?? []).map((row) => line(row, Boolean(why) && !(beside && home.beside))), put(make("div", "", { className: "days" }), ...days));
    }
    // a change reads the page, too: one goes on asking
    clearTimeout(asks_at);
    if (home.more) asks_at = setTimeout(recordings, SOON);
  } catch (e) { trouble(e); }
}

// ---- Logs ----

const log = { file: 0, level: 0, who: "", lines: [] };
const choose = (label, what) => { const s = make("select"); s.setAttribute("aria-label", label); s.addEventListener("change", () => { what(s.value); read(); }); return s; };
const file = choose("Log", (v) => { log.file = v; log.who = ""; }), level = choose("Show", (v) => { log.level = v; }), who = choose("From", (v) => { log.who = v; });
const search = make("input", "", { type: "search", placeholder: "Search" });
const fill = (s, all, now) => s.replaceChildren(...all.map(([value, text]) => make("option", text, { value, selected: String(value) === String(now) })));
const said = ([level, , , text]) => ["", "Warning: ", "Error: "][level] + text;
// by the text with the word before it, and as it is in the file
const found = () => log.lines.filter((l) => [...l.slice(1, 4), said(l)].join(" ").toLowerCase().includes(search.value.toLowerCase()));
const list = make("div", "", { className: "log" });

const draw = () => list.replaceChildren(...found().map((l) => put(make("div"), make("small", `${l[1]} ${l[2]}`), make("span", said(l), { className: ["", "warn", "bad"][l[0]] }))));

async function read() {
  try {
    const { home } = await ask(["log", log.file, log.level, log.who]);
    log.lines = home.lines;
    fill(file, home.logs.map((name, i) => [i, name]), home.file);
    fill(level, home.levels.map((name, i) => [i, name]), log.level);
    fill(who, [["", home.all[0]], ...home.names.map((n) => [n, n])], log.who);
    draw();
    tell("");
  } catch (e) { trouble(e); }
}

// The filter runs here, not on the goggles. Without it nothing is saved
async function save() {
  const { withoutPrivateLines } = await import("/private.js");
  const all = found().map(([level, , from, text, utc]) => `${utc} ${"IWE"[level]} ${from} ${text}\n`).reverse().join("");
  const { text, dropped } = withoutPrivateLines(all);
  const file = make("a", "", { href: URL.createObjectURL(new Blob(["Goggles log, times in UTC\n", text], { type: "text/plain" })), download: "goggles-log.txt" });
  file.click();
  setTimeout(() => URL.revokeObjectURL(file.href), 1000);
  tell(`Saved. Private lines removed: ${dropped}`);
}

if (clips) {
  for (const event of ["visibilitychange", "gone"]) document.addEventListener(event, recordings);
  recordings();
} else if (logs) {
  const refresh = icon(make("button"), "reload", "Refresh"), keep = icon(make("button"), "download", "Save as file");
  refresh.addEventListener("click", read);
  keep.addEventListener("click", () => save().catch(trouble));
  search.setAttribute("aria-label", "Search");
  search.addEventListener("input", draw);
  put(main, put(make("div", "", { className: "tools" }), file, level, who, search, refresh, keep), make("p", "Newest first, goggles' time. Saved file: UTC. Known names, addresses, serial numbers removed. Check file before sharing", { className: "dim" }), list);
  read();
} else {
  root.append(foot);
  addEventListener("hashchange", turn);
  document.addEventListener("visibilitychange", settings);
  turn().then(() => setTimeout(again, pause));
}
