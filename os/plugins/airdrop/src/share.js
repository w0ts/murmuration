"use strict";
// What the pages with video share: whole addresses, copying them, VLC, and logging out.
const element = (kind, text, more) => Object.assign(document.createElement(kind), { textContent: text ?? "" }, more);
const whole = (path) => location.origin + path;

/** Without https a browser has no other way than this one. */
function copied(text) {
  const field = element("textarea", text, { readOnly: true }), from = document.activeElement;
  field.style.cssText = "position:fixed;top:0;opacity:0";
  document.body.append(field);
  field.select();
  // an iPhone takes only a range
  field.setSelectionRange(0, text.length);
  const done = document.execCommand("copy");
  field.remove();
  from?.focus();
  return done;
}

/** `get`: the address, when it is pressed. */
function copier(get, name) {
  const button = icon(element("button", "", { type: "button" }), "copy", `Copy: ${name}`);
  button.addEventListener("click", () => {
    button.textContent = copied(get()) ? "Copied" : "Copy blocked";
    setTimeout(() => icon(button, "copy", `Copy: ${name}`), 1500);
  });
  return button;
}

/** So little VLC keeps back, in ms: its own second is a second late. */
const CACHE = 300;
// iPads call themselves Macs
const isPhone = /iPhone|iPad|iPod|Android/.test(navigator.userAgent) || (/Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);

/** On a phone VLC has an address of its own kind. On a computer it opens a list with this one address. */
function vlc(get, name) {
  const button = element("button", "Open", { type: "button", title: `VLC: ${name}` });
  button.addEventListener("click", () => {
    if (isPhone) { location.href = `vlc://${get()}`; return; }
    const list = `#EXTM3U\n#EXTINF:-1,${name}\n#EXTVLCOPT:network-caching=${CACHE}\n${get()}\n`;
    const file = element("a", "", { href: URL.createObjectURL(new Blob([list], { type: "audio/x-mpegurl" })), download: `${name}.m3u` });
    file.click();
    setTimeout(() => URL.revokeObjectURL(file.href), 1000);
  });
  return button;
}

/** Each [data-address] below `root`, a path, gets the goggles' name as this browser calls them, and its buttons. */
function dress(root) {
  for (const value of root.querySelectorAll("[data-address]")) {
    const get = () => whole(value.dataset.address), name = value.closest(".feed").querySelector("h2").textContent;
    value.textContent = get();
    if ("vlc" in value.dataset) value.after(vlc(get, name));
    value.parentNode.append(copier(get, name));
  }
  root.querySelector("#out")?.addEventListener("click", async () => {
    await fetch("/logout", { headers: { "X-Goggles": "1" }, cache: "no-store" }).catch(() => {});
    location.replace("/");
  });
}
