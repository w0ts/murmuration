"use strict";
// The programs that Home starts on the goggles, played by the page: home_player, which shows a recording, and home_over, which shows Home
// over the front camera. Their pictures are computed (web/c/scene.c). SPDX-License-Identifier: AGPL-3.0-or-later

function makePrograms(M, world) {
  // says where it is so often, as the simulator's (mods/home/sim/player.c); the screen changes after Home's page has
  const TELLS_MS = 50, LINGERS_MS = 150, LOCK = `${ROOT}/data/tinkerglass/run/display/over.lock`, CAMERAS = "run/display/cameras";
  const words = new TextDecoder(), text = new TextEncoder();
  let film = null, room = null, before = 0;

  /** `--picture <recording> <file>`: its small picture */
  function picture(line, name, to) {
    const clip = clipOf(name);
    if (clip) M.FS.writeFile(to, smallOf(M, clip));
    line.close();
  }

  /** `<recording> <ms> [<percent>]`, then pause, go, seek <ms>, speed <percent> (rust/home/src/player.rs) */
  function player(line, how) {
    if (how[0] === "--picture") { picture(line, how[1], how[2]); return { hears() {}, ends() {} }; }
    const [file = "", from = "0", percent = "100"] = how;
    const clip = clipOf(file);
    if (!clip) {
      line.send(text.encode("why No such recording\n"));
      line.close();
      return { hears() {}, ends() {} };
    }
    const mine = { line, clip, at: Number(from), percent: Number(percent), goes: true, tells: 0 };
    film = mine;
    const does = { pause: () => { mine.goes = false; }, go: () => { mine.goes = true; }, seek: (to) => { mine.at = Number(to); }, speed: (to) => { mine.percent = Number(to); } };
    return {
      hears([what, how]) { does[what]?.(how); mine.tells = 0; },
      ends() { if (film === mine) film = null; },
    };
  }

  function play(now, passed) {
    const { clip, line } = film, long = clip.seconds * 1000;
    if (film.goes) film.at += passed * film.percent / 100;
    film.at = Math.min(Math.max(film.at, 0), long);
    M._page_film(clip.look, Math.floor(clip.from + film.at));
    if (now < film.tells) return;
    film.tells = now + TELLS_MS;
    const is = film.percent < 0 && film.at === 0 ? "start" : film.percent > 0 && film.at >= long ? "end" : film.goes ? "go" : "pause";
    line.send(text.encode(`at ${Math.floor(film.at)} ${is}\n`));
  }

  /** It holds its lock for as long as Home is seen over the room. The front cameras are there whenever Home asks, and go with it */
  function over(line) {
    const mine = { line, held: world.hold(LOCK), until: Infinity };
    room = mine;
    world.put(CAMERAS, "");
    const ends = () => {
      if (mine.until < Infinity) return;
      M._page_let_go(mine.held);
      mine.until = performance.now() + LINGERS_MS;
    };
    return { hears: ends, ends };
  }

  const PROGRAMS = { home_player: player, home_over: over };
  for (const name of Object.keys(PROGRAMS)) { world.put(name, ""); M.FS.chmod(`${ROOT}/${name}`, 0o755); }

  M.lines.serve(`${ROOT}/data/tinkerglass/run/programs.sock`, (line) => {
    let unread = "", runs = null;
    line.onbytes = (bytes) => {
      const lines = (unread + words.decode(bytes, { stream: true })).split("\n");
      unread = lines.pop();
      for (const one of lines) {
        if (runs) { runs.hears(one.split(" ")); continue; }
        const [program, ...how] = one.split("\t"), begin = PROGRAMS[program.slice(program.lastIndexOf("/") + 1)];
        if (!begin) return line.close();
        runs = begin(line, how);
      }
    };
    line.onend = () => runs?.ends();
  });

  /** Before each of Home's rounds. What is on the screen behind Home: "film", "room" or "" */
  function step(now) {
    // after a hidden tab it goes on where it was
    const passed = Math.min(now - before, 100);
    before = now;
    if (room && now >= room.until) {
      room.line.close();
      room = null;
      if (world.there(CAMERAS)) M.FS.unlink(`${ROOT}/${CAMERAS}`);
    }
    if (film) { play(now, passed); return "film"; }
    return room ? "room" : "";
  }
  return { step, get film() { return film && { at: film.at, goes: film.goes, percent: film.percent }; } };
}
