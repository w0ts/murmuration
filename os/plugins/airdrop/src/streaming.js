"use strict";
// All about the shared video. What is set comes from Home, row by row, and is changed there, as in Settings and on the goggles: this
// page keeps nothing. Who watches, the links and the numbers come from the web page's own program.
const page = document.getElementById("streaming"), token = page.dataset.token, SOON = 1000, HOME_LATER = 3;
const put = (to, ...all) => { to.append(...all.filter(Boolean)); return to; };
const say = element("p", "", { className: "note", hidden: true });
const part = (title) => { const box = put(element("section", "", { hidden: true }), title && element("h2", title)), body = element("div"); put(page, put(box, body)); return { box, body, was: "" }; };
put(page, say);
const closed = part(), feeds = part(), viewers = part("Viewers"), links = part("Links");
const SHARING = "share";
/** Everything else that shows the video elsewhere: all rows of these services. `every`: so many questions apart, for what seldom changes by itself. `isPlain`: its note has nobody's address, a guest may see it. */
const OTHERS = [{ of: "airplaytv", box: part("TV"), every: 1, isPlain: true }, { of: "screencast", box: part("PC"), every: 5 }, { of: "airdrop", box: part("Web page"), every: 5 }];
const OFF = "Off", PRIVATE = "With password";
/** The settings of the pictures have the pictures' names. */
let now = null, homes = {}, busy = false, turn = 0;

const tell = (text) => { say.textContent = text; say.hidden = !text; };

/** `isKept`: the password is one from a change before. The goggles do not take it for everything then. */
async function ask(words, password = "", isKept = false) {
  const body = [password, ...(password && isKept ? ["kept"] : []), ...words].join("\n");
  const answer = await fetch("/settings/ask", { method: "POST", headers: { "X-Goggles": token }, body, cache: "no-store" });
  if (answer.status === 403) location.replace("/");
  if (!answer.ok) throw new Error(answer.status === 409 ? await answer.text() : "Login required. Reload");
  return answer.json();
}

/** `null`: cancelled. */
function typed(title, note, secret, value = "", most = 63) {
  const box = element("dialog"), form = element("form", "", { method: "dialog" });
  const field = element("input", "", { type: secret ? "password" : "text", value, maxLength: most, autocomplete: "off" });
  field.setAttribute("aria-label", title);
  put(form, element("h2", title), note && element("p", note, { className: "dim" }), field, put(element("p"), element("button", "OK", { value: "ok" }), element("button", "Cancel", { value: "" })));
  document.body.append(put(box, form));
  box.showModal();
  return new Promise((done) => box.addEventListener("close", () => { box.remove(); done(box.returnValue === "ok" ? field.value : null); }));
}

/** What cannot be undone, or may end the page. */
function sure(title, note) {
  const box = element("dialog"), form = element("form", "", { method: "dialog" });
  put(form, element("h2", title), element("p", note, { className: "dim" }), put(element("p"), element("button", "OK", { value: "ok" }), element("button", "Cancel", { value: "", autofocus: true })));
  document.body.append(put(box, form));
  box.showModal();
  return new Promise((done) => box.addEventListener("close", () => { box.remove(); done(box.returnValue === "ok"); }));
}

// ---- Home's rows ----

/** Of a page that can be changed now. */
const locked = ({ why, beside, home }) => Boolean(why) && !(beside && home.beside);

// The password that a guest gave, for his next plain settings (`once`): in this page only, and gone some time after the last one
const KEEPS = 5 * 60 * 1000;
let kept = "", forgets;
function keep(password) {
  clearTimeout(forgets);
  kept = password;
  if (password) forgets = setTimeout(() => keep(""), KEEPS);
}

async function change(of, what, row, text) {
  if (busy) return;
  // of the page as it was when the button was pressed
  const words = [what, ...homes[of].home.here.split("/"), row.id, row.label, row.value];
  const has = row.once ? kept : "", types = row.sure && !has;
  const password = types ? await typed("Current password", row.ask ?? "", true) : has;
  if (password === null || (types && !password)) return;
  if (row.ask && !types && !await sure(row.label, row.ask)) return;
  if (busy) return;
  busy = true;
  try {
    const got = await ask(text === undefined ? words : [...words, text], password, Boolean(has));
    if (row.once) keep(password);
    homes[of] = got;
    tell(got.home.said);
    now = await ask(["streams"]);
    draw();
  } catch (e) { if (row.once) keep(""); trouble(e); }
  busy = false;
}
const trouble = (e) => tell(e instanceof TypeError ? "Goggles not reachable" : e.message);

const SWITCH = ["Off", "On"];
/** Every value side by side: one press each. A switch only turns. */
function switcher(of, row, isLocked, all = row.choices) {
  const box = element("span", "", { className: "switch" });
  box.setAttribute("role", "group");
  box.setAttribute("aria-label", row.label);
  return put(box, ...all.map((value) => {
    const button = element("button", value, { type: "button", disabled: isLocked });
    button.dataset.of = `${of} ${row.id} ${value}`;
    button.setAttribute("aria-pressed", value === row.value);
    button.addEventListener("click", () => value !== row.value && (row.choices ? change(of, "choose", row, value) : change(of, "right", row)));
    return button;
  }));
}

function line(of, row) {
  const isLocked = locked(homes[of]), value = element("span", row.value, { className: "value" }), side = element("span", "", { className: "side" });
  const button = (text, what) => {
    const b = element("button", text, { type: "button", disabled: isLocked });
    b.dataset.of = `${of} ${row.id} ${text}`;
    b.setAttribute("aria-label", `${text}: ${row.label}`);
    b.addEventListener("click", what);
    return b;
  };
  if (row.color) value.style.color = row.color;
  if (row.choices) put(side, switcher(of, row, isLocked));
  else if (row.turn && SWITCH.includes(row.value)) put(side, switcher(of, row, isLocked, SWITCH));
  // what it says now, such as an address, is not what the button does
  else if (row.turn) put(side, value, button("›", () => change(of, "right", row)));
  else if (row.press) put(side, value, button(row.press, () => change(of, "ok", row)));
  else if (row.most) put(side, value, button("Edit", async () => { const text = await typed(row.label, "", row.secret !== undefined, row.text ?? "", row.most); if (text !== null) change(of, "type", row, text); }));
  else put(side, value);
  return put(element("div", "", { className: "row" }), element("b", row.shown ?? row.label), element("small", row.state || row.help), side);
}

const rows_of = (of) => homes[of]?.home?.rows ?? [];
/** What cannot be done now, or not by this one, is in Settings, with the reason. */
const usable = (row) => !row.off && (row.choices || row.turn || row.press || row.most);
/** The row that makes another link for this picture. With one picture alone it has no name. Viewers have a list of their own here. */
const new_link = (name) => { const all = rows_of(SHARING).filter((r) => r.press && r.press !== "End"); return all.find((r) => r.label.endsWith(`: ${name}`)) ?? all.find((r) => !r.label.includes(":")); };

// ---- one picture ----

function address(what, help, path, isVlc) {
  const value = element("span", "", { className: "value" });
  value.dataset.address = path;
  if (isVlc) value.dataset.vlc = "";
  return put(element("div", "", { className: "row" }), element("b", what), element("small", help), put(element("span", "", { className: "side" }), value));
}

const size = (bytes) => (bytes * 8 / 1e6).toFixed(1);
function numbers(one) {
  if (one.mode === OFF) return "";
  const many = `${one.viewers === 1 ? "1 viewer" : `${one.viewers} viewers`}${one.note ? `. Front camera: ${one.note}` : ""}`;
  if (one.why) return one.state;
  if (!one.pictures) return many;
  return `${one.wide}x${one.high}, ${Math.round(one.pictures)} pictures/s, ${size(one.bytes)} Mbit/s, ${many}`;
}

function feed(one) {
  const row = rows_of(SHARING).find((r) => r.label === one.name), box = element("section", "", { className: "feed" });
  const head = put(element("div", "", { className: "head" }), element("h2", one.name));
  if (one.mode !== OFF && !one.why) put(head, element("a", "Watch", { className: "button main", href: one.watch }));
  const live = element("p", numbers(one), { className: "dim" });
  live.dataset.live = one.id;
  put(box, head, row && put(element("div", "", { className: "row" }), element("b", "Access"), element("small"), put(element("span", "", { className: "side" }), switcher(SHARING, row, locked(homes[SHARING])))), live);
  if (one.mode === OFF) return box;
  const isPrivate = one.mode === PRIVATE, file = isPrivate && one.link ? one.link : one.file, link = isPrivate && new_link(one.name);
  return put(box, address("Browser", "", one.watch), address("VLC", "", file, true), address("OBS", "Media Source, Local File off", file), link && line(SHARING, { ...link, shown: "New link" }));
}

// ---- who watches ----

const long = (s) => s < 60 ? `${s} s` : s < 3600 ? `${Math.floor(s / 60)} min` : `${Math.floor(s / 3600)} h ${Math.floor(s / 60) % 60} min`;
function viewer(one, mayEnd) {
  const end = element("button", "End", { type: "button" });
  end.dataset.of = `end ${one.n}`;
  // a guest gets no address, and types the password for each
  const from = one.from ? `, ${one.from}` : "";
  end.setAttribute("aria-label", `End: ${one.kind}${from}`);
  end.addEventListener("click", async () => { try {
    const password = mayEnd ? "" : await typed("Current password", "", true);
    if (!mayEnd && !password) return;
    await ask(["end", one.n], password);
    now = await ask(["streams"]); draw(); } catch (e) { trouble(e); } });
  const since = element("span", long(one.seconds), { className: "value" });
  since.dataset.since = one.n;
  return put(element("div", "", { className: "row" }), element("b", one.kind), element("small", `${one.picture}${from}`), put(element("span", "", { className: "side" }), since, end));
}

// ---- all of it ----

/** Drawn anew only when it is another one: a button may be under the finger. `key`: what it is made of. */
function fill(to, key, all) {
  const text = JSON.stringify(key);
  to.box.hidden = !all.length;
  if (text === to.was) return;
  to.was = text;
  const focus = document.activeElement?.dataset?.of;
  to.body.replaceChildren(...all);
  dress(to.body);
  if (focus) [...to.body.querySelectorAll("[data-of]")].find((b) => b.dataset.of === focus)?.focus();
}

function draw() {
  const sharing = homes[SHARING];
  if (!now || !sharing) return;
  // without one there is nothing over the Wi-Fi: only a computer on the cable gets here
  fill(closed, now.password, now.password ? [] : [put(element("div", "", { className: "row" }), element("b", "Wi-Fi: Password needed"), element("small", "Settings, General, Device"), put(element("span", "", { className: "side" }), element("a", "Set", { className: "button", href: "/settings" })))]);
  const names = now.streams.map((s) => s.name), has = (one) => !sharing.home?.rows || rows_of(SHARING).some((r) => r.label === one.name);
  const streams = now.streams.filter(has);
  const fixed = streams.map(({ viewers: _, wide, high, pictures, bytes, ...rest }) => rest);
  fill(feeds, [fixed, sharing], streams.map(feed));
  for (const one of streams) page.querySelector(`[data-live="${one.id}"]`).textContent = numbers(one);
  // the addresses, and their "New link", are above already
  const others = rows_of(SHARING).filter((r) => !names.includes(r.label) && usable(r) && !r.press);
  fill(links, [others, sharing.why], others.map((r) => line(SHARING, r)));
  for (const { of, box, isPlain } of OTHERS) {
    const rows = rows_of(of).filter(usable), note = (isPlain || now.may_end) && homes[of]?.home?.note;
    fill(box, [rows, note, homes[of]?.why], [rows.length && note && element("p", note, { className: "dim" }), ...rows.map((r) => line(of, r))].filter(Boolean));
  }
  const watching = now.viewers;
  fill(viewers, [now.may_end, watching.map(({ seconds: _, ...rest }) => rest)], watching.map((one) => viewer(one, now.may_end)));
  for (const one of watching) viewers.body.querySelector(`[data-since="${one.n}"]`).textContent = long(one.seconds);
  if (sharing.why && locked(sharing)) tell(`Read only: ${sharing.why}`); else if (say.textContent.startsWith("Read only")) tell("");
}

async function again() {
  if (!busy && !document.hidden && !document.querySelector("dialog")) {
    try {
      // Home has to look at its rows for each question: less often
      const round = turn++ / HOME_LATER, due = Number.isInteger(round) ? [SHARING, ...OTHERS.filter((o) => round % o.every === 0).map((o) => o.of)] : [];
      for (const of of due) { const got = await ask(["service", of]); if (!busy) homes[of] = got; }
      const got = await ask(["streams"]);
      if (!busy) { now = got; if (say.textContent === "Goggles not reachable") tell(""); draw(); }
    } catch (e) { trouble(e); }
  }
  setTimeout(again, SOON);
}
dress(page);
again();
