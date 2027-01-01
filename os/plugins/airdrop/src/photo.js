"use strict";
// A photo for a drone's tile, from this phone or computer. It is decoded and cut out here: the goggles get the pixels of the tile, and
// nothing else that is in the file, such as the place where it was taken.
const WIDE = 417, HIGH = 286;
/** The shorter side of what is kept while it is cut: enough for the largest zoom. */
const SHORT = 1144, ZOOM = 4;
const TYPES = "image/jpeg,image/png,image/webp";         // an iPhone makes a JPEG of its own kind for these

const surface = (width, height) => Object.assign(document.createElement("canvas"), { width: Math.round(width), height: Math.round(height) });

function choose_file() {
  const field = make("input", "", { type: "file", accept: TYPES, hidden: true });
  document.body.append(field);
  return new Promise((done) => {
    field.addEventListener("change", () => done(field.files[0]));
    field.addEventListener("cancel", () => done(null));
    field.click();
  }).finally(() => field.remove());
}

/** Upright, whatever the camera says of its side. */
async function decoded(file) {
  const all = await createImageBitmap(file).catch(() => { throw new Error("Image not readable"); });
  const part = Math.min(1, SHORT / Math.min(all.width, all.height)), kept = surface(Math.max(1, all.width * part), Math.max(1, all.height * part));
  const c = kept.getContext("2d");
  c.imageSmoothingQuality = "high";
  c.drawImage(all, 0, 0, kept.width, kept.height);
  all.close();
  return kept;
}

/** Which part of a picture of this size is on the tile: never beyond its sides. `x`, `y`: its middle, of 1. */
function part_of({ width, height }, { zoom, x, y }) {
  const s = Math.max(WIDE / width, HIGH / height) * zoom, w = WIDE / s, h = HIGH / s;
  const within = (at, all, one) => Math.min(Math.max(at * all, one / 2), all - one / 2) / all;
  return { s, w, h, x: within(x, width, w), y: within(y, height, h) };
}

/** RGB565, line by line, behind "TGP1" and both sides: as Home keeps its pictures (rust/home/src/previews.rs). `rgba`: of WIDE x HIGH. */
function tgp(rgba) {
  const out = new Uint8Array(8 + WIDE * HIGH * 2), view = new DataView(out.buffer);
  out.set([84, 71, 80, 49]);
  view.setUint16(4, WIDE, true);
  view.setUint16(6, HIGH, true);
  const to = (i, most) => Math.round(rgba[i] * most / 255);
  for (let i = 0, at = 8; at < out.length; i += 4, at += 2) view.setUint16(at, to(i, 31) << 11 | to(i + 1, 63) << 5 | to(i + 2, 31), true);
  return out;
}

/** A photo as it goes to the goggles: behind the line that says which drone. */
function with_word(word, pixels) {
  const first = new TextEncoder().encode(`${word}\n`), all = new Uint8Array(first.length + pixels.length);
  all.set(first);
  all.set(pixels, first.length);
  return all;
}

/** The tile with the photo: moved by finger, mouse or arrow keys, larger by slider, wheel or two fingers. `null`: cancelled. */
async function cut_out(file, { name, about }) {
  const all = await decoded(file), tile = surface(WIDE, HIGH), c = tile.getContext("2d", { willReadFrequently: true });
  const color = (of) => getComputedStyle(document.documentElement).getPropertyValue(`--${of}`);
  let now = { zoom: 1, x: .5, y: .5 };
  const photo = () => {
    const { s, w, h, x, y } = part_of(all, now);
    c.fillStyle = color("back");
    c.fillRect(0, 0, WIDE, HIGH);
    c.imageSmoothingQuality = "high";
    c.drawImage(all, w * s / 2 - x * all.width * s, h * s / 2 - y * all.height * s, all.width * s, all.height * s);
  };
  // as on the goggles (rust/home/src/photo.rs): darker below, and the name on it
  const draw = () => {
    photo();
    const dark = c.createLinearGradient(0, 150, 0, 190);
    dark.addColorStop(0, `${color("back")}00`);
    dark.addColorStop(1, `${color("back")}c8`);
    c.fillStyle = dark;
    c.fillRect(0, 150, WIDE, HIGH - 150);
    for (const [text, font, of, y] of [[name, "700 34px", "text", 215], [about, "26px", "dim", 253]]) {
      [c.font, c.fillStyle] = [`${font} Home,sans-serif`, color(of)];
      c.fillText(text, 29, y, WIDE - 58);
    }
  };
  const box = make("dialog", "", { className: "cut" }), form = make("form", "", { method: "dialog" });
  // of its own: the styles of the Screen tab are for every canvas in a page
  const frame = make("div", "", { tabIndex: 0 });
  frame.setAttribute("role", "group");
  frame.setAttribute("aria-label", "Image section: arrow keys");
  tile.style.cssText = "display:block;width:100%;border-radius:14px";
  frame.attachShadow({ mode: "open" }).append(tile);
  const size = make("input", "", { type: "range", min: 1, max: ZOOM, step: .01, value: 1 });
  size.setAttribute("aria-label", "Zoom");
  const set = (next) => {
    now = { ...now, ...next };
    now.zoom = Math.min(Math.max(now.zoom, 1), ZOOM);
    const { x, y } = part_of(all, now);
    now = { ...now, x, y };
    size.value = now.zoom;
    draw();
  };
  /** By so many points of the tile. */
  const move = (dx, dy) => { const { s } = part_of(all, now); set({ x: now.x - dx / s / all.width, y: now.y - dy / s / all.height }); };
  const fingers = new Map();
  const apart = () => { const [a, b] = [...fingers.values()]; return Math.hypot(a.x - b.x, a.y - b.y) || 1; };
  frame.addEventListener("pointerdown", (e) => { frame.setPointerCapture(e.pointerId); fingers.set(e.pointerId, { x: e.clientX, y: e.clientY }); });
  frame.addEventListener("pointermove", (e) => {
    const was = fingers.get(e.pointerId);
    if (!was) return;
    const before = fingers.size === 2 && apart(), scale = WIDE / frame.clientWidth / fingers.size;
    fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    move((e.clientX - was.x) * scale, (e.clientY - was.y) * scale);
    if (before) set({ zoom: now.zoom * apart() / before });
  });
  for (const end of ["pointerup", "pointercancel"]) frame.addEventListener(end, (e) => fingers.delete(e.pointerId));
  frame.addEventListener("wheel", (e) => { e.preventDefault(); set({ zoom: now.zoom * Math.exp(-e.deltaY / 400) }); }, { passive: false });
  frame.addEventListener("keydown", (e) => {
    const by = { ArrowLeft: [12, 0], ArrowRight: [-12, 0], ArrowUp: [0, 12], ArrowDown: [0, -12] }[e.key];
    if (by) { e.preventDefault(); move(...by); }
  });
  size.addEventListener("input", () => set({ zoom: Number(size.value) }));
  put(form, make("h2", "Photo"), frame, size, put(make("p"), make("button", "Save", { value: "ok" }), make("button", "Cancel", { value: "" })));
  document.body.append(put(box, form));
  draw();
  box.showModal();
  await new Promise((done) => box.addEventListener("close", done));
  box.remove();
  if (box.returnValue !== "ok") return null;
  photo();
  return tgp(c.getImageData(0, 0, WIDE, HIGH).data);
}
