"use strict";
// A receiver's picture for who has no login. What comes: watch.rs
const canvas = document.querySelector("canvas"), pen = canvas.getContext("2d"), none = document.querySelector(".note");
let stop = null;

function shows(is) {
  none.hidden = is;
  canvas.hidden = !is;
  if (!is) pen.clearRect(0, 0, canvas.width, canvas.height);
}

async function draw(record, signal) {
  if (record[0] !== 80) return;
  const [w, h, top] = [1, 3, 5].map((i) => record[i] | record[i + 1] << 8);
  const strip = await createImageBitmap(new Blob([record.subarray(7)], { type: "image/jpeg" }));
  if (signal.aborted) return;
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
  pen.drawImage(strip, 0, top);
  strip.close();
  shows(true);
}

async function watch(mine) {
  let silent;
  // the goggles say something each second
  const hears = () => { clearTimeout(silent); silent = setTimeout(() => mine.abort(), 5000); };
  hears();
  try {
    const answer = await fetch("/video/live", { headers: { "X-Goggles": "1" }, cache: "no-store", credentials: "omit", signal: mine.signal });
    if (!answer.ok) return;
    const reader = answer.body.getReader();
    for (let have = new Uint8Array(0);;) {
      const { done, value } = await reader.read();
      if (done) return;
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
  await watch(mine).catch(() => {});
  if (stop !== mine) return;
  stop = null;
  shows(false);
  setTimeout(run, 2000);
}
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) return run();
  stop?.abort();
  stop = null;
  shows(false);
});
run();
