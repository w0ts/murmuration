"use strict";
// The player of the recordings, over the whole window. home.js gives it the recordings, in the order of the page.
const player = (() => {
  const STEP = 10, STAYS = 2000, APART = 0.15;
  const node = (kind, more, ...inside) => { const n = Object.assign(document.createElement(kind), more); n.append(...inside); return n; };
  const button = (name, text, what) => { const b = icon(node("button", { type: "button" }), name, text); b.addEventListener("click", () => { what(); b.blur(); }); return b; };
  const minutes = (s) => { const two = (n) => String(Math.floor(n)).padStart(2, "0"), h = Math.floor(s / 3600); return `${h ? `${h}:${two(s / 60 % 60)}` : Math.floor(s / 60)}:${two(s % 60)}`; };

  const video = node("video", { playsInline: true, preload: "auto" }), sound = node("audio", { preload: "auto" });
  const title = node("b"), time = node("small"), say = node("p", { className: "note", hidden: true });
  const at = node("input", { type: "range", min: 0, max: 1, step: "any", value: 0 });
  at.setAttribute("aria-label", "Position");
  const pause = button("play", "Play", () => toggle()), back = button("previous", "Previous (P)", () => go(-1)), next = button("next", "Next (N)", () => go(1));
  const take = icon(node("a", { className: "button" }), "download", "Download"), wide = button("full", "Full screen (F)", () => whole());
  const box = node("dialog", { id: "player" }, video, sound,
    node("div", { className: "top" }, title, take, back, next, wide, button("close", "Close (Esc)", () => box.close())),
    say, node("div", { className: "under" }, pause, at, time));
  document.body.append(box);

  let all = [], now = null, later = 0, again = false, moves = false;
  const tell = (text) => { say.textContent = text; say.hidden = !text; if (text) show(); };
  /** On an iPhone only the video itself has a full screen, with the buttons of iOS, and only once it is known. */
  function whole() {
    if (document.fullscreenElement) document.exitFullscreen();
    else if (box.requestFullscreen) box.requestFullscreen();
    else if (video.readyState >= HTMLMediaElement.HAVE_METADATA) video.webkitEnterFullscreen?.();
  }

  wide.hidden = !box.requestFullscreen && !video.webkitEnterFullscreen;
  document.addEventListener("fullscreenchange", () => {
    const isFull = document.fullscreenElement === box;
    icon(wide, isFull ? "small" : "full", isFull ? "Leave full screen (F)" : "Full screen (F)");
  });

  // ---- the bars ----

  function show() {
    box.classList.add("over");
    clearTimeout(later);
    later = setTimeout(hide, STAYS);
  }
  /** They stay while it stands still, while there is something to say, and under the mouse. */
  function hide() {
    if (video.paused || !say.hidden || box.querySelector(".top:hover,.under:hover,:focus-visible")) later = setTimeout(hide, 500);
    else box.classList.remove("over");
  }
  function paint() {
    const long = video.duration || 0;
    const does = video.paused ? "Play" : "Pause";
    if (pause.title !== does) icon(pause, does.toLowerCase(), does);
    if (!moves) { at.max = long || 1; at.value = video.currentTime; }
    time.textContent = long ? `${minutes(moves ? at.value : video.currentTime)} / ${minutes(long)}` : "";
  }

  // ---- the recording ----

  const src = (file) => `/play/${file}`;
  /** Its sound is a file of its own: it follows the picture. */
  function follow() {
    if (!sound.src) return;
    if (Math.abs(sound.currentTime - video.currentTime) > APART) sound.currentTime = video.currentTime;
    if (video.paused || video.readyState < 3) sound.pause(); else if (sound.paused && !sound.ended) sound.play().catch(() => {});
  }
  const toggle = () => { if (video.paused) video.play().catch(() => {}); else video.pause(); };
  const jump = (to) => { video.currentTime = Math.min(Math.max(to, 0), video.duration || 0); show(); };

  function load(from) {
    tell("");
    video.src = src(now.files[0]);
    const wav = now.files.find((file) => /\.wav$/i.test(file));
    if (wav) sound.src = src(wav); else sound.removeAttribute("src");
    if (from) video.currentTime = from;
    video.play().catch(() => {});
  }
  const near = (by) => { const i = all.indexOf(now); for (let n = i + by; i >= 0 && all[n]; n += by) if (!all[n].no) return all[n]; return null; };
  function begin(one) {
    [now, again] = [one, false];
    title.textContent = one.name;
    take.href = `/f/${one.files[0]}`;
    [back.disabled, next.disabled] = [!near(-1), !near(1)];
    load(0);
    show();
  }
  const go = (by) => { const one = near(by); if (one) begin(one); };

  /** The browser does not say why: the goggles are asked. */
  async function failed() {
    if (!now || !video.error) return;
    const mine = now, from = video.currentTime, { code } = video.error;
    const answer = await fetch(video.src, { headers: { Range: "bytes=0-0" }, cache: "no-store" }).catch(() => null);
    if (now !== mine) return;
    if (!answer) return tell("Goggles not reachable");
    if (answer.status === 404) {
      // renamed or deleted meanwhile: the page looks again
      document.dispatchEvent(new Event("gone"));
      return tell("Recording not found");
    }
    if (!answer.ok) return tell((await answer.text()).trim());
    // the connection was lost on the way
    if (code === MediaError.MEDIA_ERR_NETWORK && !again) { again = true; return load(from); }
    tell("Format not supported by this browser");
  }

  for (const event of ["play", "pause", "timeupdate", "durationchange", "seeked"]) video.addEventListener(event, () => { paint(); follow(); });
  for (const event of ["playing", "waiting", "seeking"]) video.addEventListener(event, follow);
  video.addEventListener("playing", () => { again = false; });
  video.addEventListener("pause", show);
  video.addEventListener("error", failed);
  video.addEventListener("click", toggle);
  video.addEventListener("dblclick", whole);
  at.addEventListener("input", () => { moves = true; paint(); show(); });
  at.addEventListener("change", () => { moves = false; jump(Number(at.value)); at.blur(); });
  let mouse = "";
  box.addEventListener("pointermove", (e) => { const place = `${e.screenX} ${e.screenY}`; if (place !== mouse) { mouse = place; show(); } });
  box.addEventListener("pointerdown", show);
  box.addEventListener("focusin", show);

  const KEYS = { " ": toggle, ArrowLeft: () => jump(video.currentTime - STEP), ArrowRight: () => jump(video.currentTime + STEP), f: whole, p: () => go(-1), n: () => go(1) };
  box.addEventListener("keydown", (e) => {
    const does = KEYS[e.key.length === 1 ? e.key.toLowerCase() : e.key];
    if (!does || e.metaKey || e.ctrlKey || e.altKey || (e.key === " " && e.target.closest("button, a"))) return;
    e.preventDefault();
    if (!e.repeat || e.key.startsWith("Arrow")) does();
  });
  box.addEventListener("close", () => {
    now = null;
    clearTimeout(later);
    if (document.fullscreenElement) document.exitFullscreen();
    // else the goggles go on sending
    for (const one of [video, sound]) { one.pause(); one.removeAttribute("src"); one.load(); }
  });

  return {
    /** Why this browser does not play it; empty when it may. */
    no: (one) => one.why || (/H\.265/.test(one.about) && !video.canPlayType('video/mp4; codecs="hvc1.1.6.L123.B0"') ? "H.265: not supported by this browser" : ""),
    /** `recordings`: { name, files, no }, as they stand in the page. */
    list(recordings) { all = recordings; if (now) { now = all.find((one) => one.files[0] === now.files[0]) ?? now; [back.disabled, next.disabled] = [!near(-1), !near(1)]; } },
    open(file) { const one = all.find((r) => r.files[0] === file); if (!one) return; if (!box.open) box.showModal(); box.focus(); begin(one); },
  };
})();
