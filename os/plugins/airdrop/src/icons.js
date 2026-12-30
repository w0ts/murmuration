"use strict";
// Pictures in place of words on the buttons, drawn like those of the goggles' home screen (rust/home/src/icons.rs): 48 x 48, lines of
// 4.2 with round ends.
const ICONS = {
  previous: "M34 10 16 24l18 14zM11 10v28",
  next: "M14 10l18 14-18 14zM37 10v28",
  play: "M15 9l22 15-22 15z",
  pause: "M16 10v28M32 10v28",
  download: "M24 6v24M14 21l10 10 10-10M8 40h32",
  full: "M7 17V7h10M31 7h10v10M41 31v10H31M17 41H7V31",
  small: "M17 7v10H7M41 17H31V7M31 41V31h10M7 31h10v10",
  close: "M11 11l26 26M37 11 11 37",
  reload: "M39 24a15 15 0 1 1-5-11.2M35 4v10H25",
  left: "M29 9 14 24l15 15",
  right: "M19 9l15 15-15 15",
  up: "M9 30l15-15 15 15",
  down: "M9 18l15 15 15-15",
  ok: "M24 11a13 13 0 1 0 .1 0",
  back: "M20 10 9 21l11 11M10 21h20a9 9 0 0 1 0 18h-8",
  turn: "M8 20h14v21H8zM21 8a17 17 0 0 1 17 17M30 21l8 8 7-8",
  edit: "M8 40l2-9L32 9l7 7-22 22zM27 14l7 7",
  copy: "M17 17h22v22H17zM11 31H9V9h22v2",
  feed: "M6 11h36v26H6zM20 18l10 6-10 6z",
  buttons: "M18 7h12v11h11v12H30v11H18V30H7V18h11z",
};

/** `text`: its name for screen readers, and the hint under the mouse. */
function icon(b, name, text = b.title) {
  const make = (kind, all) => Object.entries(all).reduce((n, [key, value]) => { n.setAttribute(key, value); return n; }, document.createElementNS("http://www.w3.org/2000/svg", kind));
  const svg = make("svg", { viewBox: "0 0 48 48", "aria-hidden": "true" });
  svg.append(make("path", { d: ICONS[name] }));
  b.classList.add("icon");
  b.title = text;
  b.setAttribute("aria-label", text);
  b.replaceChildren(svg);
  return b;
}
for (const b of document.querySelectorAll("[data-icon]")) icon(b, b.dataset.icon);
