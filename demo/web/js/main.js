"use strict";
// Home's rounds, and which of the two views is open. Both are the goggles' own web page (site.js). SPDX-License-Identifier: AGPL-3.0-or-later

const RECEIVER_MS = 50, SIGNS_MS = 100;
const GROUND = { "": 0, picture: 1, noise: 2, film: 3, room: 4 };
const SOUNDS = "/g/data/tinkerglass/run/display/ui-sound.sock";

const $ = (id) => document.getElementById(id);

/** A touch lets a browser sound only when the finger has gone, a mouse at once */
function listenFor(where, touched) {
  for (const kind of ["pointerdown", "pointerup", "keydown"]) where.addEventListener(kind, (e) => { if (where.navigator.userActivation?.isActive ?? kind !== "pointerdown") touched(e); }, true);
}

/** Who has asked their computer for less motion sees the front camera's landscape stand */
function heedMotion(M) {
  const less = matchMedia("(prefers-reduced-motion: reduce)");
  const say = () => M._page_still(Number(less.matches));
  less.addEventListener("change", say);
  say();
}

function run(M, world, site, programs, sound) {
  const measured = { rounds: 0, pictures: 0, round_ms: 0, picture_ms: 0, longest_ms: 0, first_ms: 0 };
  let receivers = performance.now(), signs = 0, air = "";
  function frame() {
    const began = performance.now();
    // hidden for a while: the receivers do not catch up
    receivers = Math.max(receivers, began - 1000);
    for (; receivers + RECEIVER_MS <= began; receivers += RECEIVER_MS) M._receivers_step();
    if (began >= signs) {
      signs = began + SIGNS_MS;
      world.signs(began);
      air = world.air();
      sound.play(M._page_sound_chosen());
    }
    M._page_ground(GROUND[programs.step(began) || air]);
    const goes_on = M._home_round();
    const drawn = performance.now(), at = M._page_picture();
    site.show(at);
    const ended = performance.now();
    measured.rounds++;
    measured.round_ms += drawn - began;
    measured.longest_ms = Math.max(measured.longest_ms, ended - began);
    if (at) { measured.pictures++; measured.picture_ms += ended - drawn; measured.first_ms ||= ended; }
    if (goes_on) return requestAnimationFrame(frame);
    $("say").textContent = "Home closed. Reload";
    $("say").hidden = false;
  }
  requestAnimationFrame(frame);
  return measured;
}

/** "goggles": the page's tab Screen, pressed by who wears them. "web": the page as from a computer beside them */
function makeViews(M, site) {
  let path = "/settings";
  function choose(which, where = path) {
    for (const one of ["goggles", "web"]) $(`to-${one}`).setAttribute("aria-pressed", String(one === which));
    if (which === "web") path = where;
    const wears = which === "goggles";
    document.body.classList.toggle("wearer", wears);
    M._home_wears(Number(wears));
    // a finger's arrow for the tabs would lie on Home's title: the bar of the demo has the same
    site.open(wears ? "/screen" : where, wears ? "<style>@media(pointer:coarse){#arrow{display:none}}</style>" : "");
  }
  $("to-goggles").addEventListener("click", () => choose("goggles"));
  $("to-web").addEventListener("click", () => choose("web"));
  return choose;
}

async function begin(data) {
  const M = await homeModule({
    wasmBinary: data.wasm, preRun: [(m) => Object.assign(m.ENV, environment)],
    print: (text) => console.info(text), printErr: (text) => console.info(text),
  });
  const world = makeWorld(M, data), sound = makeSound(M), programs = makePrograms(M, world);
  const touched = () => { sound.wake(); M._page_touched(); };
  const site = makeSite(M, world, data, $("page"), (where) => choose("web", where), touched), choose = makeViews(M, site);
  window.goggles = { site, M, world, choose, sound, programs };
  M.lines.hear(SOUNDS, ([what]) => sound.play(M._page_sound(what)));
  listenFor(window, touched);
  heedMotion(M);
  if (!M._home_begin()) throw new Error("Home did not start");
  $("say").hidden = true;
  $("about").addEventListener("click", () => $("licences").showModal());
  // the keyboard is the page's again
  $("licences").addEventListener("close", () => $("page").contentWindow.focus());
  choose("goggles");
  window.goggles.measured = run(M, world, site, programs, sound);
}

const bytesOf = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
/** What the build has packed with gzip */
const opened = async (bytes) => new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
async function unpacked(packed) {
  const all = (group) => Object.fromEntries(Object.entries(group).map(([name, text]) => [name, bytesOf(text)]));
  const films = packed.clips.films.map((f) => ({ ...f, sps: bytesOf(f.sps), pps: bytesOf(f.pps), data: bytesOf(f.data) }));
  return { ...packed, wasm: await opened(bytesOf(packed.wasm)), clips: { ...packed.clips, films }, fonts: all(packed.fonts), site: { ...packed.site, letters: all(packed.site.letters) } };
}
unpacked(PACKED).then(begin).catch((e) => { $("say").textContent = e.message; console.error(e); });
