"use strict";
// A recording for the page's own player: an MP4 as long as the recording is, out of a flight of a few seconds (web/clips.mjs) again and
// again. SPDX-License-Identifier: AGPL-3.0-or-later

/** @param data.clips what clips.json has: w, h, rate, key and for each look { sps, pps, sizes, data } */
function makeFilms({ w, h, rate, key, films }) {
  const TICKS = 1000 * rate, FRAME = 1000, UNITY = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000];
  const short = (...numbers) => { const b = new Uint8Array(numbers.length * 2), v = new DataView(b.buffer); numbers.forEach((n, i) => v.setUint16(i * 2, n)); return b; };
  const made = new Map();

  function index(sps, pps, sizes, start) {
    const frames = sizes.length, long = frames * FRAME, keys = Array.from({ length: Math.ceil(frames / key) }, (_, i) => i * key + 1);
    // profile, constraints and level are the SPS's own; 4:2:0 with 8 bits
    const how = box("avcC", Uint8Array.of(1, sps[1], sps[2], sps[3], 0xff, 0xe1), short(sps.length), sps, Uint8Array.of(1), short(pps.length), pps, Uint8Array.of(0xfd, 0xf8, 0xf8, 0));
    const entry = box("avc1", zeros(6), short(1), zeros(16), short(w, h), big(0x480000, 0x480000, 0), short(1), zeros(32), short(24, 0xffff), how);
    const table = box("stbl", box("stsd", big(0, 1), entry), box("stts", big(0, 1, frames, FRAME)), box("stss", big(0, keys.length, ...keys)),
      box("stsc", big(0, 1, 1, frames, 1)), box("stsz", big(0, 0, frames, ...sizes)), box("stco", big(0, 1, start)));
    const media = box("mdia", box("mdhd", big(0, 0, 0, TICKS, long), short(0x55c4, 0)), box("hdlr", big(0, 0), ascii("vide"), zeros(13)),
      box("minf", box("vmhd", big(1, 0, 0)), box("dinf", box("dref", big(0, 1), box("url ", big(1)))), table));
    const track = box("trak", box("tkhd", big(3, 0, 0, 1, 0, long, 0, 0, 0, 0, ...UNITY, w << 16, h << 16)), media);
    return box("moov", box("mvhd", big(0, 0, 0, TICKS, long, 0x10000, 0x01000000, 0, 0, ...UNITY, 0, 0, 0, 0, 0, 0, 2)), track);
  }

  function make({ look, from, seconds }) {
    const film = films[look], frames = seconds * rate, first = Math.round(from * rate / 1000);
    if (first % key) throw new Error(`a recording begins at a whole picture, not at ${first}`);
    const sizes = Array.from({ length: frames }, (_, i) => film.sizes[(first + i) % film.sizes.length]);
    const sum = (all) => all.reduce((n, one) => n + one, 0);
    // the round once, from the recording's beginning on
    const cut = sum(film.sizes.slice(0, first)), round = new Blob([film.data.subarray(cut), film.data.subarray(0, cut)]);
    const all = sum(sizes), whole = Math.floor(all / round.size);
    const kind = box("ftyp", ascii("isom"), big(512), ascii("isomavc1mp41")), before = index(film.sps, film.pps, sizes, 0).length + kind.length + 8;
    return new Blob([kind, index(film.sps, film.pps, sizes, before), big(all + 8), ascii("mdat"), ...Array(whole).fill(round), round.slice(0, all - whole * round.size)], { type: "video/mp4" });
  }

  /** Its address. `name`: the recording's file; "" when there is no such recording */
  return function film(name) {
    const clip = clipOf(name);
    if (!clip) return "";
    if (!made.has(name)) made.set(name, URL.createObjectURL(make(clip)));
    return made.get(name);
  };
}
