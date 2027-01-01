"use strict";
const canvas = document.querySelector("canvas"), pen = canvas.getContext("2d", { alpha: false });
const why = document.getElementById("why");
const say = (text) => { why.textContent = text; why.hidden = !text; if (text) show(); };
let stop = null;

// ---- the tabs: away, for they would lie over what is to be clicked. An arrow opens and closes them ----

const STAYS = 2000;
const root = document.documentElement, looks = document.body.classList;
const full = document.getElementById("full"), arrow = document.getElementById("arrow"), pad = document.getElementById("pad"), padButton = document.getElementById("keys"), turner = document.getElementById("turn"), pictures = [...document.querySelectorAll("canvas, video")];
let later = 0, closed = -Infinity;

/** The pointer. */
function show() {
  looks.add("over");
  clearTimeout(later);
  later = setTimeout(hide, STAYS);
}
function hide() {
  if (why.hidden && !looks.contains("open")) looks.remove("over"); else later = setTimeout(hide, 500);
}

function openTabs(isOpen) {
  if (!isOpen && looks.contains("open")) closed = performance.now();
  looks.toggle("open", isOpen);
  arrow.setAttribute("aria-expanded", isOpen);
  icon(arrow, isOpen ? "up" : "down");
  // Enter means the goggles again
  arrow.blur();
}
arrow.addEventListener("click", (e) => { if (e.timeStamp - closed >= TWICE) openTabs(!looks.contains("open")); });
/** A click beside the open tabs only closes them. The second of a double one is none either. */
addEventListener("pointerdown", (e) => {
  if (!looks.contains("open") || e.target.closest?.(".tabs, #arrow, #turn, #pad")) return;
  e.stopPropagation();
  openTabs(false);
}, true);

/** What the keys take at the right, and below the picture. */
const COLUMN = 48, BELOW = 340;
const mouseOnly = matchMedia("(pointer:fine)");
/** The keys' column takes the black of both sides first, then a little of the picture; with a mouse the keys are small rather than that. Where a page is that high, they are below the picture and take nothing. */
function putKeys() {
  const { offsetWidth: wide, offsetHeight } = document.body, high = looks.contains("turned") ? offsetHeight : root.clientHeight;
  const isThere = !pad.hidden && !padButton.hidden, isBelow = high - wide * HIGH / WIDE >= BELOW;
  looks.toggle("below", isThere && isBelow);
  looks.toggle("beside", isThere && !isBelow);
  looks.toggle("small", mouseOnly.matches && !isBelow && wide - high * WIDE / HIGH < COLUMN);
}

/** The arrow is beside the picture where that leaves room (across, a phone has its notch lower down there), and else in its corner, where Home has nothing to click. */
function putArrow() {
  putKeys();
  const area = sizeOf(canvas), size = arrow.offsetWidth, scale = Math.min(area.width / WIDE, area.height / HIGH);
  const [side, above] = [area.left + (area.width - WIDE * scale) / 2, (area.height - HIGH * scale) / 2];
  const [x, y] = side >= size ? [Math.min((side - size) / 2, 14), 10] : above >= size ? [8, Math.min((above - size) / 2, 10)] : [side + 2, above + 2];
  arrow.classList.toggle("on", side < size && above < size);
  arrow.style.setProperty("--shut-x", `${x}px`);
  arrow.style.setProperty("--shut-y", `${y}px`);
  // under the arrow, or beside it
  const isUnder = side >= size;
  turner.style.setProperty("--turn-x", `${isUnder ? x : x + size + 4}px`);
  turner.style.setProperty("--turn-y", `${isUnder ? y + size + 4 : y}px`);
}

function whole() {
  if (document.fullscreenElement) document.exitFullscreen(); else root.requestFullscreen?.();
  full.blur();
}

/** Where it is on the goggles' screen, as they count it. `null`: beside the picture. */
const WIDE = 1920, HIGH = 1080;
/** Where it is on the page, as the page is turned. */
const spot = (e) => looks.contains("turned") ? { x: e.clientY, y: root.clientWidth - e.clientX } : { x: e.clientX, y: e.clientY };
const sizeOf = (picture) => ({ left: picture.offsetLeft, width: picture.offsetWidth, height: picture.offsetHeight });
const scaleOf = (box) => Math.min(box.width / WIDE, box.height / HIGH);
function place(e) {
  if (isAlone) return null;
  const picture = pictures.find((p) => !p.hidden), box = sizeOf(picture), size = scaleOf(box), on = spot(e);
  const x = Math.floor((on.x - box.left - (box.width - WIDE * size) / 2) / size);
  const y = Math.floor((on.y - (box.height - HIGH * size) / 2) / size);
  return x >= 0 && y >= 0 && x < WIDE && y < HIGH ? { x, y } : null;
}

new ResizeObserver(putArrow).observe(canvas);
// then the finger and the wheel move the browser's view
self.visualViewport?.addEventListener("resize", () => looks.toggle("zoomed", visualViewport.scale > 1.01));

let mouse = "";
addEventListener("pointermove", (e) => { const now = `${e.screenX} ${e.screenY}`; if (now !== mouse) { mouse = now; show(); } });
const plain = (e) => !e.metaKey && !e.ctrlKey && !e.altKey;
addEventListener("keydown", (e) => { if (e.key.toLowerCase() === "f" && plain(e) && !e.repeat) whole(); });
full.addEventListener("click", whole);
full.hidden = !root.requestFullscreen;
document.addEventListener("fullscreenchange", () => {
  const isFull = Boolean(document.fullscreenElement);
  openTabs(false);
  icon(full, isFull ? "small" : "full", isFull ? "Leave full screen (F)" : "Full screen (F)");
});
show();

// ---- a phone held upright: its page cannot turn it. So the picture lies across, as for its top at the left, until the phone turns the page ----

const narrow = matchMedia("(max-width:520px) and (pointer:coarse)"), PHONE = 600;
let isUpright = false;
try { isUpright = Boolean(localStorage.getItem("upright")); } catch { /* across again next time */ }
/** By the width: the address bar and a keyboard change the height. Half of a screen that lies across is narrow, too. */
function turn() {
  const isPhone = narrow.matches && Math.min(screen.width, screen.height) < PHONE && !screen.orientation?.type.startsWith("landscape");
  looks.toggle("turned", isPhone && !isUpright);
  turner.hidden = !isPhone;
  putArrow();
}
turner.addEventListener("click", () => {
  isUpright = !isUpright;
  try { localStorage.setItem("upright", isUpright ? "1" : ""); } catch { /* across again next time */ }
  turn();
  turner.blur();
});
narrow.addEventListener("change", turn);
screen.orientation?.addEventListener("change", turn);
turn();

// ---- the goggles' buttons ----

const KEYS = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right", Enter: "ok", Escape: "back", Backspace: "back" };
/** So often it is said what is held: the goggles let go of it when they do not hear it. */
const AGAIN = 200, LOOK = 1000;
/** So many words may be on their way, each on a line of its own, and so many are in one. */
const LINES = 4, WORDS = 9;
/** A press that has not come through for so long is not done any more, here nor on the goggles. An answer is waited for so long. */
const OLD = 1000, SLOWEST = 3000;
/** The clocks do not go quite alike: by so much for each answer, in ms. */
const DRIFT = 0.1;

/** A click is held for so long, as a right click: longer than the goggles take for a long press. */
const LONG = 800;
/** A finger that rests so long means a right click. */
const RESTS = 500;
/** The second click of a double click is no press. */
const TWICE = 350, NEAR_BY = 30, MOVES = 12;
/** So far beside its key a finger has left it. */
const SLIPS = 12;
/** A row of a list, as the goggles count it. Never more than one in PACE ms, and none is kept for later. */
const ROW = 82, PACE = 60;
/** The wheel at rest for so long: what comes then is meant anew. A line of it, where it counts in lines. */
const PAUSE = 200, LINE = 16;
/** So much slower over NOW ms than over LATELY, and it is the trackpad that rolls on, not the hand. */
const NOW = 60, LATELY = 200, SLOWER = 0.9, FRAME = 16;
/** Unless it holds its speed for STEADY ms. Nor does a trackpad repeat a step after a GAP, or steps of BIG. */
const STEADY = 120, HOLDS = 0.93, GAP = 50, BIG = 50;
const NEEDED = "Remote control: Password needed", WHERE = "Login or USB";

function remote(pad) {
  const icon = document.getElementById("keys"), off = document.getElementById("off"), buttons = [...pad.querySelectorAll("button")];
  // the same after a reload: another one would have to wait until this one has gone
  let who = crypto.getRandomValues(new Uint32Array(1))[0];
  try { who = sessionStorage.getItem("who") ?? who; sessionStorage.setItem("who", who); } catch { /* another one each time */ }
  // each change is said at once, and with every word after it until the goggles have answered: one may be overtaken by the next, or
  // lost. The goggles know them by their number. "" lets go
  let changes = [];
  // above those before the reload
  let held = "", word = "", since = 0, number = Date.now(), answered = 0, ahead = null, said = "", asking = 0, fails = 0, renewing = null, timer = 0, gone = 0;

  function paint() {
    const [key] = held.split("@");
    for (const b of buttons) { b.disabled = Boolean(said); b.classList.toggle("down", b.dataset.key === key); }
  }
  /** What is not said yet never is, and nothing is held. */
  function forget() {
    changes = [];
    if (held) since = performance.now();
    held = word = "";
  }
  /** `text`: why no press counts, beside the picture as long as it is so. Then nothing is held any more. */
  function tell(text) {
    said = text;
    if (text) forget();
    off.hidden = !text;
    const [what, where] = off.children;
    if (what.textContent !== text) what.textContent = text;
    where.textContent = text === NEEDED ? WHERE : "";
    const isOff = text === NEEDED;
    if (icon.hidden !== isOff) { icon.hidden = isOff; putArrow(); }
    paint();
  }
  /** Somebody presses. */
  function why() {
    off.classList.add("hit");
    clearTimeout(gone);
    gone = setTimeout(() => off.classList.remove("hit"), 1000);
  }

  /** Of a click that did not count, above it. */
  const late = document.getElementById("late");
  let fades = 0;
  /** `on`: of a button, in the middle of the picture. */
  function missed(text, on = last) {
    late.textContent = text;
    late.hidden = false;
    const half = late.offsetWidth / 2 + 8, x = Math.min(Math.max(on.x, half), document.body.offsetWidth - half);
    late.style.cssText = `left:${x}px;top:${Math.max(on.y, late.offsetHeight + 24)}px`;
    clearTimeout(fades);
    fades = setTimeout(() => { late.hidden = true; }, 1200);
  }

  /** The goggles' clock is so far ahead of ours: each answer has it. The one that was the fastest is the nearest, and none is too far ahead.
   * Far behind: they have started again. */
  function hearClock(at) {
    const now = at - performance.now();
    ahead = ahead === null || now < ahead - SLOWEST ? now : Math.max(now, ahead - DRIFT);
  }
  /** When it was pressed, by the goggles' clock: they do none that is old, nor one from before the wearer's own. */
  const numbered = ({ n, at }) => ahead === null ? n : `${n},${Math.floor(at + ahead)}`;

  /** `words`: the newest last. */
  async function ask(words, token) {
    const newest = words.at(-1), before = words.slice(0, -1).map((w) => `\n${numbered(w)} ${w.button}`).join("");
    const answer = await fetch("/settings/ask", { method: "POST", cache: "no-store", signal: AbortSignal.timeout(SLOWEST),
      headers: { "X-Goggles": token }, body: `\nkeys\n${who}\n${numbered(newest)}\n${newest.button}${before}` });
    if (!answer.ok) return answer.text();
    const { why: first, home } = await answer.json(), text = first || home.off;
    if (Number.isFinite(home.at)) hearClock(home.at);
    // the other buttons still count
    if (home.no) missed(home.no, middle());
    // only a change: when it is said again the page may be the new one, as it was meant
    const press = home.late && words.findLast((w) => w.isChange && w.button && !isScroll(w));
    if (press) {
      const isOld = words.some((w) => w.isChange && performance.now() - w.at >= OLD);
      missed(isOld ? "Connection slow" : "Page changed", press.button.includes("@") ? last : middle());
      // the others were meant for where it leads
      forget();
      paint();
    } else if (home.late && isScroll(words.at(-1))) roll.isOver = true;
    return text && `Remote control off: ${text}`;
  }

  const middle = () => { const { left, width, height } = sizeOf(pictures.find((p) => !p.hidden) ?? canvas); return { x: left + width / 2, y: height / 2 }; };

  /** Without a new page full screen would end. */
  async function renew() {
    if (!document.fullscreenElement) return false;
    const page = await fetch("/screen", { cache: "no-store" }).then((a) => a.ok ? a.text() : "").catch(() => "");
    const token = new DOMParser().parseFromString(page, "text/html").getElementById("pad")?.dataset.token;
    const isNew = Boolean(token) && token !== pad.dataset.token;
    if (isNew) pad.dataset.token = token;
    return isNew;
  }

  const isScroll = (word) => /^(up|down)@/.test(word.button);
  function change(button) {
    const at = performance.now();
    if (!/^(up|down)@/.test(button)) since = at;
    changes = [...changes.filter((w) => !isScroll(w)), { n: ++number, button, isChange: true, isSaid: false, at }];
    say();
  }

  /** What is new, or that it is still so. */
  async function say() {
    clearTimeout(timer);
    timer = setTimeout(say, held ? AGAIN : LOOK);
    // what was pressed after it was meant for where it leads
    if (changes.some((w) => performance.now() - w.at >= OLD)) tell("Goggles not responding");
    if (asking >= LINES) return;
    // a row is scrolled at once or not at all: it is never said again, nor beside another word
    const words = changes.filter((w) => !w.isSaid || !isScroll(w)).slice(0, WORDS), token = pad.dataset.token;
    if (words.length < WORDS && words.every((w) => w.isSaid)) words.push({ n: ++number, button: word, at: since });
    for (const word of words) word.isSaid = true;
    const { n } = words.at(-1);
    asking++;
    const text = await ask(words, token).catch((e) => e.name === "TimeoutError" || fails >= LINES - 1 ? "Goggles not responding" : null);
    asking--;
    fails = text === null ? fails + 1 : 0;
    // it broke off: a newer one has the same words, else they are said once more
    if (text === null) {
      if (n === number || changes.some((w) => !w.isSaid)) say();
      return;
    }
    // the goggles have started again, or the password was changed
    if (text === "Page expired. Reload") {
      // their clock is another one, and nothing from before is meant for them. Only at the first of the answers that say so
      if (token === pad.dataset.token) {
        ahead = null;
        forget();
        paint();
      }
      if (token === pad.dataset.token && !await (renewing ??= renew().finally(() => { renewing = null; }))) return location.reload();
      return say();
    }
    if (n > answered) {
      answered = n;
      changes = changes.filter((w) => w.n > n);
      tell(text);
    }
    if (changes.some((w) => !w.isSaid)) say();
  }

  function hold(key) {
    if (key === held) return;
    if (said && key) return why();
    // nor before the goggles have said how late it is there
    if (key && ahead === null) return;
    held = key;
    // a button says which page it is for, as a click does
    known = pageSeen() || known;
    word = key && known && !key.includes("@") ? `${key}#${known}` : key;
    paint();
    change(word);
  }
  /** A click ends by itself. */
  const letGo = () => { if (!held.includes("@")) hold(""); };

  /** Where the mouse is, or the finger, and the page that is seen there. */
  let press = null, last = { at: -TWICE, x: 0, y: 0 };
  const apart = (e, p, most) => { const { x, y } = spot(e); return Math.hypot(x - p.x, y - p.y) > most; };
  function click({ at, page }, isLong) {
    if (said) return why();
    if (held) return;
    // what is not known is not pressed
    if (!page) return missed("Page not ready");
    const word = `ok@${at.x},${at.y},${page}`;
    hold(word);
    if (isLong) setTimeout(() => { if (held === word) hold(""); }, LONG); else hold("");
  }
  /** What scrolls now: the wheel until it rests, or a finger until it is lifted. Over: the goggles have another page since. */
  let roll = {}, went = 0, known = "";
  function scroll(at, far) {
    if (said) return why();
    // while the rows move, the picture has no number yet. The first one stands for all of the hand's way: no other page is meant
    known = pageSeen() || known;
    roll.page ??= known || null;
    if (held || !at || !roll.page || roll.isOver) return;
    const row = ROW * scaleOf(sizeOf(canvas)), now = performance.now();
    roll.way = (roll.way * far > 0 ? roll.way : 0) + far;
    if (Math.abs(roll.way) < row) return;
    if (!changes.length && now - went >= PACE) {
      [roll.way, went] = [0, now];
      change(`${far > 0 ? "down" : "up"}@${at.x},${at.y},${roll.page}`);
    } else roll.way = Math.sign(far) * row;
  }
  function wheel(e) {
    const by = e.deltaY, size = Math.abs(by);
    // sideways, and the zoom, are the browser's
    if (!plain(e) || size <= Math.abs(e.deltaX) || looks.contains("zoomed")) return;
    e.preventDefault();
    const goesOn = e.timeStamp - roll.at < PAUSE, since = goesOn ? Math.max(e.timeStamp - roll.at, 1) : FRAME;
    if (!goesOn || by * roll.by < 0) roll = { way: 0, now: 0, lately: 0, same: 0, mark: Infinity, marked: e.timeStamp, isOver: goesOn && roll.isOver };
    // by the time, for two of them may come as one
    const mean = (before, ms) => before + (size / since - before) * (1 - Math.exp(-since / ms));
    const same = by === roll.by ? roll.same + 1 : 0;
    Object.assign(roll, { at: e.timeStamp, by, same, now: mean(roll.now, NOW), lately: mean(roll.lately, LATELY) });
    if (e.timeStamp - roll.marked >= STEADY) {
      if (roll.now >= roll.mark * HOLDS) roll.lately = roll.now;
      Object.assign(roll, { mark: roll.now, marked: e.timeStamp });
    }
    const isHand = e.deltaMode || (same && since >= GAP) || (same > 1 && size >= BIG) || roll.now >= roll.lately * SLOWER;
    // a Mac counts a mouse's wheel in 65536ths of 40 points, and a slow notch is only 4 points: each is a row
    const parts = by * 65536 / 40, isNotch = by % 0.5 !== 0 && Math.abs(parts - Math.round(parts)) < 1e-6;
    if (isNotch || isHand) scroll(place(e), isNotch ? by * Infinity : by * (e.deltaMode ? LINE : 1));
  }

  function drop() { clearTimeout(press?.rests); press = null; }
  function down(e) {
    const isMore = press || !e.isPrimary;
    drop();
    const at = place(e), isRight = e.button === 2 || (e.button === 0 && e.ctrlKey);
    if (isMore || !at || (e.button !== 0 && !isRight)) return;
    const isAgain = e.timeStamp - closed < TWICE || (e.timeStamp - last.at < TWICE && !apart(e, last, NEAR_BY));
    last = { at: e.timeStamp, ...spot(e) };
    if (isAgain) return;
    press = { id: e.pointerId, ...spot(e), at, page: pageSeen(), isRight };
    if (e.pointerType === "touch") press.rests = setTimeout(() => { const p = press; drop(); click(p, true); }, RESTS);
  }
  function up(e) {
    const p = press;
    if (e.pointerId !== p?.id) return;
    drop();
    if (!p.isDrag && !apart(e, p, MOVES)) click(p, p.isRight);
  }
  function move(e) {
    const p = press, { x, y } = spot(e);
    if (e.pointerId !== p?.id) return;
    if (p.isDrag) {
      scroll(p.at, p.y - y);
      p.y = y;
    } else if (apart(e, p, MOVES)) {
      drop();
      // a finger draws the page along
      if (e.pointerType !== "touch" || Math.abs(x - p.x) > Math.abs(y - p.y)) return;
      roll = { way: 0, page: p.page || known || null };
      press = { ...p, y, isDrag: true };
    }
  }
  for (const picture of pictures) {
    picture.addEventListener("pointerdown", down);
    picture.addEventListener("pointerup", up);
    picture.addEventListener("pointermove", move);
    picture.addEventListener("wheel", wheel, { passive: false });
    for (const end of ["pointercancel", "pointerleave"]) picture.addEventListener(end, drop);
    picture.addEventListener("contextmenu", (e) => e.preventDefault());
    picture.addEventListener("dblclick", () => { if (said === SWITCHED_OFF) whole(); });
  }

  function open(isOpen) {
    pad.hidden = !isOpen;
    icon.setAttribute("aria-expanded", isOpen);
    icon.blur();
    try { localStorage.setItem("pad", isOpen ? "" : "hidden"); } catch { /* there again next time */ }
    putArrow();
  }
  let isHidden = false;
  try { isHidden = localStorage.getItem("pad") === "hidden"; } catch { /* there */ }
  open(!isHidden);
  icon.addEventListener("click", () => open(pad.hidden));

  for (const b of buttons) {
    b.tabIndex = -1;
    // another finger may hold another one since
    const { key } = b.dataset, end = () => { if (held === key) letGo(); };
    b.addEventListener("pointerdown", (e) => { b.setPointerCapture(e.pointerId); hold(key); });
    b.addEventListener("pointermove", (e) => {
      const { left, right, top, bottom } = b.getBoundingClientRect();
      if (e.clientX < left - SLIPS || e.clientX > right + SLIPS || e.clientY < top - SLIPS || e.clientY > bottom + SLIPS) end();
    });
    for (const ends of ["pointerup", "pointercancel", "lostpointercapture"]) b.addEventListener(ends, end);
    // else it has the focus, and Enter is its own
    for (const no of ["contextmenu", "mousedown"]) b.addEventListener(no, (e) => e.preventDefault());
  }
  addEventListener("keydown", (e) => {
    if (!plain(e)) return;
    if (e.key.toLowerCase() === "i" && !e.repeat) return open(pad.hidden);
    const key = KEYS[e.key];
    // Enter on a tab of the bar opens it
    if (!key || (e.key === "Enter" && e.target.closest?.("a, button"))) return;
    e.preventDefault();
    if (!e.repeat) hold(key);
  });
  addEventListener("keyup", (e) => { if (held && KEYS[e.key] === held) letGo(); });
  addEventListener("blur", letGo);
  addEventListener("pagehide", letGo);
  document.addEventListener("visibilitychange", () => { if (document.hidden) letGo(); });
  say();
}
remote(pad);

// ---- the picture: DJI's video, or the goggles' small pictures while there is none ----

const cinema = document.querySelector("video");
let film = null, plays = Film.canPlay(), page = "", size = [1920, 1080];
/** The receiver's picture alone: there is nothing of Home to click. */
let isAlone = false;
/** The receiver's video, with what lies over it apart, as pictures. */
let isLaid = false;
/** Panels or their page have come since the video's last picture: they belong to the small pictures. */
let isAhead = false;
/** Why there are only small pictures. */
const small = document.getElementById("small"), feed = document.getElementById("feed");
let isFeed = false;
try { isFeed = Boolean(feed) && localStorage.getItem("feed") === "only"; } catch { /* all of it */ }
feed?.setAttribute("aria-pressed", isFeed);
feed?.addEventListener("click", () => {
  isFeed = !isFeed;
  feed.setAttribute("aria-pressed", isFeed);
  feed.blur();
  try { localStorage.setItem("feed", isFeed ? "only" : ""); } catch { /* all of it next time */ }
  again();
});
/** The number of Home's page that is in the picture now. Empty: not known. */
function pageSeen() { return cinema.hidden || !film || isLaid ? page : film.page(); }

function noFilm(keeps = false) {
  if (film) film.end();
  film = null;
  looks.remove("live");
  cinema.hidden = true;
  if (keeps) return;
  page = "";
  clear();
}

/** Home's panels beside a receiver, over its picture or its video. */
const panels = Object.assign(document.createElement("canvas"), { id: "panels" }), over = panels.getContext("2d");
panels.setAttribute("aria-hidden", "true");
cinema.after(panels);
const cut = document.createElement("canvas"), scissors = cut.getContext("2d", { alpha: false, willReadFrequently: true });
let clears = 0;
function clear() { clears++; over.clearRect(0, 0, panels.width, panels.height); }
/** A strip of them. Its JPEG file is twice as high: the colours as strong as they are opaque, and below them how opaque. No file: clear. */
const ROWS = 48;
async function lay(record) {
  const [w, h, top] = [1, 3, 5].map((i) => record[i] | record[i + 1] << 8);
  if (panels.width !== w || panels.height !== h) { panels.width = w; panels.height = h; }
  if (record.length === 7) return over.clearRect(0, top, w, ROWS);
  const since = clears, strip = await createImageBitmap(new Blob([record.subarray(7)], { type: "image/jpeg" }));
  // it is one from before
  if (since !== clears) return strip.close();
  if (cut.width !== w || cut.height !== 2 * ROWS) { cut.width = w; cut.height = 2 * ROWS; }
  scissors.drawImage(strip, 0, 0);
  strip.close();
  const { data } = scissors.getImageData(0, 0, w, 2 * ROWS), half = w * ROWS * 4, tile = new ImageData(w, ROWS);
  for (let i = 0; i < half; i += 4) {
    const opacity = data[half + i];
    // what JPEG leaves of nothing
    if (opacity < 4) continue;
    for (const c of [0, 1, 2]) tile.data[i + c] = data[i + c] * 255 / opacity;
    tile.data[i + 3] = opacity;
  }
  over.putImageData(tile, 0, top);
}

/** An iPhone may refuse to play, as in Low Power Mode. */
const STARTS = 4000;
/** Its first picture covers the last small one. */
function project(record) {
  if (!film) {
    const mine = film = new Film(cinema, size);
    cinema.addEventListener("timeupdate", () => { if (film === mine) { cinema.hidden = false; if (!isLaid) clear(); looks.add("live"); say(""); } }, { once: true });
    if (!self.MediaSource) setTimeout(() => { if (film === mine && (cinema.hidden || cinema.paused)) { plays = false; stop?.abort(); } }, STARTS);
  }
  const ms = new DataView(record.buffer, record.byteOffset).getUint32(2, true);
  if (film.add(ms, record[1] === 1, record.subarray(6))) return;
  // this browser cannot after all
  plays = false;
  throw new Error("Reconnecting");
}

async function take(record) {
  if (record[0] === 86) isAhead = false;
  if (record[0] === 78 || record[0] === 79) isAhead = true;
  if (record[0] === 84) return say(new TextDecoder().decode(record.subarray(1)));
  if (record[0] === 86) return project(record);
  if (record[0] === 83) { noFilm(); size = [1, 3].map((i) => record[i] | record[i + 1] << 8); [isAlone, isLaid] = [record[5] === 1, record[5] === 2]; return; }
  if (record[0] === 79) return lay(record);
  if (record[0] === 87) { small.textContent = new TextDecoder().decode(record.subarray(1)); small.hidden = !small.textContent; return; }
  if (record[0] === 78) {
    const now = new TextDecoder().decode(record.subarray(1));
    if (film && !isLaid) film.turn(now); else page = now;
    return;
  }
  if (film) noFilm(isLaid && isAhead);
  const [w, h, top] = [1, 3, 5].map((i) => record[i] | record[i + 1] << 8);
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
  const strip = await createImageBitmap(new Blob([record.subarray(7)], { type: "image/jpeg" }));
  pen.drawImage(strip, 0, top);
  strip.close();
  looks.add("live");
  if (!why.hidden) say("");
}

async function watch(signal) {
  [size, isAlone, isLaid] = [[1920, 1080], false, false];
  clear();
  const answer = await fetch(isFeed && plays ? "/screen/feed" : plays ? "/screen/film" : "/screen/live", { headers: { "X-Goggles": "1" }, cache: "no-store", signal });
  // logged out
  if (answer.status === 403) location.replace("/");
  if (!answer.ok) { const text = await answer.text(); throw new Error(text === "Ended" ? ENDED : text); }
  const reader = answer.body.getReader();
  let have = new Uint8Array(0);
  for (;;) {
    const { done, value } = await reader.read();
    if (done) throw new Error("Disconnected. Reconnecting.");
    const all = new Uint8Array(have.length + value.length);
    all.set(have);
    all.set(value, have.length);
    let from = 0;
    while (all.length - from >= 4) {
      const long = new DataView(all.buffer).getUint32(from, true);
      if (all.length - from < 4 + long) break;
      // one after the other: when this is slow, the goggles send less
      await take(all.subarray(from + 4, from + 4 + long));
      from += 4 + long;
    }
    have = all.slice(from);
  }
}

/** By the user, on the page "Streaming": it goes on with a click. */
const ENDED = "Ended. Click to watch";
why.addEventListener("click", () => { if (why.textContent === ENDED) { say("Connecting"); run(); } });

// nothing is sent to a page that nobody sees
async function run() {
  if (document.hidden || stop) return;
  const mine = stop = new AbortController();
  try { await watch(mine.signal); } catch (e) {
    if (!mine.signal.aborted) say(e instanceof TypeError ? "Goggles not responding. Reconnecting." : e.message);
  }
  if (stop === mine) { noFilm(); small.hidden = true; stop = null; if (why.textContent !== ENDED) setTimeout(run, 2000); }
}
function leave() {
  small.hidden = true;
  if (stop) { stop.abort(); stop = null; noFilm(); }
}
function again() { leave(); run(); }
document.addEventListener("visibilitychange", () => { if (document.hidden) leave(); else run(); });
run();

// ---- a fine grain over the picture ----
// The video keeps none of the goggles' own, and a soft sky gets steps. It is drawn once for each size, and costs the goggles nothing.
// Overlay: black stays black. Not over the receiver's picture alone

/** So much brighter or darker than the middle grey of 128, at most. */
const GRAIN = 5, SIDE = 128;
const grain = Object.assign(document.createElement("canvas"), { id: "grain" });
grain.setAttribute("aria-hidden", "true");
cinema.after(grain);
/** Each point against those around it: fine, and without patches. */
function grains() {
  const raw = Float32Array.from({ length: SIDE * SIDE }, Math.random);
  const at = (x, y) => raw[(y + SIDE) % SIDE * SIDE + (x + SIDE) % SIDE];
  const tile = new ImageData(SIDE, SIDE);
  for (let i = 0; i < raw.length; i++) {
    const x = i % SIDE, y = Math.floor(i / SIDE);
    const off = raw[i] - (at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1)) / 4;
    const grey = 128 + Math.round(Math.max(-1, Math.min(off * 1.6, 1)) * GRAIN);
    tile.data.set([grey, grey, grey, 255], i * 4);
  }
  return tile;
}
const grained = document.createElement("canvas");
grained.width = grained.height = SIDE;
grained.getContext("2d").putImageData(grains(), 0, 0);
/** As fine as the browser's points, but never more of them than the video has: on a large screen it would only cost. */
function drawGrain() {
  const [wide, high] = [grain.offsetWidth, grain.offsetHeight];
  if (!wide || !high) return;
  const scale = Math.min(devicePixelRatio, size[0] / wide, size[1] / high);
  const [w, h] = [wide, high].map((n) => Math.max(1, Math.floor(n * scale)));
  if (grain.width === w && grain.height === h) return;
  [grain.width, grain.height] = [w, h];
  const to = grain.getContext("2d");
  to.fillStyle = to.createPattern(grained, "repeat");
  to.fillRect(0, 0, w, h);
}
new ResizeObserver(drawGrain).observe(grain);
cinema.addEventListener("resize", drawGrain);
/** The window on another screen: the same size, another density. Each question is for one density only. */
function followDensity() {
  matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener("change", () => { drawGrain(); followDensity(); }, { once: true });
}
followDensity();
