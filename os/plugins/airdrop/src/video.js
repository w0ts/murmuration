"use strict";
// One picture: the video that the page names, or for visitors a receiver's small pictures. What comes: watch.rs
const canvas = document.querySelector("canvas"), pen = canvas.getContext("2d"), none = document.querySelector(".note");
const cinema = document.querySelector("video"), full = document.getElementById("full"), more = document.getElementById("again");
/** `isIn`: with a login, which is sent only then: else the browser would ask for one. */
const { film: path, live: small = path ? "" : "/video/live" } = document.querySelector("main").dataset, isIn = "in" in document.querySelector("main").dataset;
const NONE = none.textContent, ENDED = "Ended";
let stop = null, film = null, why = "", size = [1920, 1080], plays = Boolean(cinema) && Film.canPlay();

function shows(is) {
  none.hidden = is;
  if (!is) none.textContent = NONE;
  canvas.hidden = !is;
  if (!is) pen.clearRect(0, 0, canvas.width, canvas.height);
  if (!is) noFilm();
}

function noFilm() {
  if (!film) return;
  film.end();
  film = null;
  cinema.hidden = true;
}

/** Its first picture covers the last small one. */
function project(record) {
  if (!film) {
    const mine = film = new Film(cinema, size);
    cinema.addEventListener("timeupdate", () => { if (film === mine) { cinema.hidden = false; none.hidden = true; } }, { once: true });
  }
  if (film.add(new DataView(record.buffer, record.byteOffset).getUint32(2, true), record[1] === 1, record.subarray(6))) return;
  plays = false;
  throw new Error("This browser cannot play the video");
}

async function draw(record, signal) {
  if (record[0] === 86) return project(record);
  if (record[0] === 83) { noFilm(); size = [1, 3].map((i) => record[i] | record[i + 1] << 8); return; }
  if (record[0] !== 80) return;
  noFilm();
  const [w, h, top] = [1, 3, 5].map((i) => record[i] | record[i + 1] << 8);
  const strip = await createImageBitmap(new Blob([record.subarray(7)], { type: "image/jpeg" }));
  if (signal.aborted) return;
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
  pen.drawImage(strip, 0, top);
  strip.close();
  shows(true);
}

async function watch(mine) {
  if (path && plays && await from(path, mine)) return;
  if (small) await from(small, mine);
}

/** False: there is nothing now. */
async function from(path, mine) {
  let silent;
  size = [1920, 1080];
  // the goggles say something each second
  const hears = () => { clearTimeout(silent); silent = setTimeout(() => mine.abort(), 5000); };
  hears();
  try {
    const answer = await fetch(path, { headers: { "X-Goggles": "1" }, cache: "no-store", credentials: isIn ? "same-origin" : "omit", signal: mine.signal });
    if (answer.status === 401 || answer.status === 403) return gone(mine);
    if (!answer.ok) {
      why = await answer.text();
      return false;
    }
    const reader = answer.body.getReader();
    for (let have = new Uint8Array(0);;) {
      const { done, value } = await reader.read();
      if (done) return true;
      hears();
      const all = new Uint8Array(have.length + value.length);
      all.set(have);
      all.set(value, have.length);
      let from = 0, end;
      while (all.length - from >= 4 && (end = from + 4 + new DataView(all.buffer).getUint32(from, true)) <= all.length) {
        await draw(all.subarray(from + 4, end), mine.signal);
        from = end;
      }
      have = all.slice(from);
    }
  } finally { clearTimeout(silent); }
}

// nothing is sent to a page that nobody sees
async function run() {
  if (document.hidden || stop) return;
  const mine = stop = new AbortController();
  why = "";
  await watch(mine).catch(() => {});
  if (stop !== mine) return;
  stop = null;
  shows(false);
  // the goggles say why only to who is in
  if (why) none.textContent = why;
  // ended by the user: it does not come back by itself
  if (why === ENDED) more.hidden = false; else setTimeout(run, 2000);
}
more?.addEventListener("click", () => { more.hidden = true; run(); });

/** Not for this browser any more: the first page says what is. */
function gone(mine) {
  if (path) location.replace("/");
  mine.abort();
  return true;
}

function whole() { if (document.fullscreenElement) document.exitFullscreen(); else document.documentElement.requestFullscreen?.(); full.blur(); }
if (full) {
  full.hidden = !document.documentElement.requestFullscreen;
  full.addEventListener("click", whole);
  cinema.addEventListener("dblclick", whole);
  addEventListener("keydown", (e) => { if (e.key.toLowerCase() === "f" && !e.metaKey && !e.ctrlKey && !e.repeat) whole(); });
}
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) return run();
  stop?.abort();
  stop = null;
  shows(false);
});
run();
