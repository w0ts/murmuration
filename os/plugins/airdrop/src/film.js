"use strict";
// The goggles' finished H.264 video in a <video>, packed as MP4 pieces (ISO 14496-12 and -15): a page without https has no
// other way to its decoder.

const u16 = (...all) => all.flatMap((n) => [n >>> 8 & 255, n & 255]);
const u32 = (...all) => all.flatMap((n) => [n >>> 24 & 255, n >>> 16 & 255, n >>> 8 & 255, n & 255]);
const zeros = (n) => new Array(n).fill(0);

function joined(parts) {
  const all = new Uint8Array(parts.reduce((sum, p) => sum + p.length, 0));
  let at = 0;
  for (const p of parts) { all.set(p, at); at += p.length; }
  return all;
}
const box = (name, ...parts) => {
  const body = joined(parts);
  return joined([u32(body.length + 8), [...name].map((c) => c.charCodeAt(0)), body]);
};

/** The pieces between the start codes, without the zeros behind them. */
function pieces(data) {
  const starts = [];
  for (let i = 0; i + 3 <= data.length; i++) {
    if (data[i + 2] > 1) i += 2;
    else if (data[i] === 0 && data[i + 1] === 0 && data[i + 2] === 1) { starts.push(i); i += 2; }
  }
  return starts.map((start, n) => {
    let end = starts[n + 1] ?? data.length;
    while (end > start + 3 && data[end - 1] === 0) end--;
    return data.subarray(start + 3, end);
  }).filter((piece) => piece.length);
}

/** A thousand to the second. */
function beginning(sps, pps, w, h) {
  const matrix = u32(65536, 0, 0, 0, 65536, 0, 0, 0, 0x40000000);
  const avcC = box("avcC", [1, sps[1], sps[2], sps[3], 255, 225], u16(sps.length), sps, [1], u16(pps.length), pps);
  const avc1 = box("avc1", zeros(6), u16(1), zeros(16), u16(w, h), u32(0x480000, 0x480000, 0), u16(1), zeros(32), u16(24, 65535), avcC);
  const none = (name) => box(name, u32(0, 0));
  const stbl = box("stbl", box("stsd", u32(0, 1), avc1), none("stts"), none("stsc"), box("stsz", u32(0, 0, 0)), none("stco"));
  const minf = box("minf", box("vmhd", u32(1, 0, 0)), box("dinf", box("dref", u32(0, 1), box("url ", u32(1)))), stbl);
  const mdia = box("mdia", box("mdhd", u32(0, 0, 0, 1000, 0), u16(0x55c4, 0)),
    box("hdlr", u32(0, 0), [118, 105, 100, 101], zeros(13)), minf);
  const tkhd = box("tkhd", u32(3, 0, 0, 1, 0, 0, 0, 0, 0, 0), matrix, u32(w * 65536, h * 65536));
  const mvhd = box("mvhd", u32(0, 0, 0, 1000, 0, 65536), u16(256), zeros(10), matrix, zeros(24), u32(2));
  return joined([box("ftyp", [105, 115, 111, 53], u32(0), [105, 115, 111, 53]),
    box("moov", mvhd, box("trak", tkhd, mdia), box("mvex", box("trex", u32(0, 1, 1, 0, 0, 0))))]);
}

/** One picture. Times in ms. */
function piece(number, at, long, isKey, content) {
  const moof = (offset) => box("moof", box("mfhd", u32(0, number)), box("traf",
    box("tfhd", u32(0x020000, 1)), box("tfdt", u32(0x01000000, Math.floor(at / 2 ** 32), at >>> 0)),
    box("trun", u32(0x000701, 1, offset, long, content.length, isKey ? 0x02000000 : 0x01010000))));
  return joined([moof(moof(0).length + 8), box("mdat", content)]);
}

/** So far behind the newest picture it plays at least, and more on an uneven line, by as much as pictures came late there lately: up to
 * MOST_NEAR. Beyond FAR it jumps. In seconds. */
const NEAR = 0.01, MOST_NEAR = 0.1, FAR = 0.3, KEEP = 4;
/** What was late counts for less with each picture that is not. */
const FORGETS = 0.97;
/** It hurries by so much, or holds back, for each second that it is off, and never by more than MOST. */
const PULLS = 4, MOST = 0.25;
/** Smaller changes of its speed are left out: Safari halts for a moment at each. */
const STEP = 0.05;
/** What one picture lasts, in ms, until the next one takes its place: nobody knows when that comes. Longer pauses are left out. */
const LONGEST = 100;

/** An iPhone has only the second one, from iOS 17.1 on. It opens only where the video says disableremoteplayback. */
const SOURCE = self.MediaSource ?? self.ManagedMediaSource;

class Film {
  static canPlay(kind = "avc1.640034") { return Boolean(SOURCE?.isTypeSupported(`video/mp4; codecs="${kind}"`)); }

  /** `size`: of its pictures. */
  constructor(video, size) {
    this.video = video;
    this.size = size;
    this.waiting = [];
    /** Which page is seen from when on, in ms. */
    this.pages = [];
    this.number = 0;
    this.at = 0;
    this.last = null;
    // by the clocks of both: how late a picture was, against the one that was the fastest. In ms
    [this.early, this.late] = [Infinity, 0];
    // the picture that is really on the screen; without it, the player's clock
    this.seen = null;
    const shown = (_, { mediaTime }) => { this.seen = mediaTime * 1000 + 1; this.ask = video.requestVideoFrameCallback(shown); };
    this.ask = video.requestVideoFrameCallback?.(shown);
    this.source = new SOURCE();
    this.source.addEventListener("sourceopen", () => this.push());
    this.url = URL.createObjectURL(this.source);
    video.src = this.url;
  }

  /** `ms`: the goggles' clock. False: it cannot go on. */
  add(ms, isKey, data) {
    const all = pieces(data), of = (kind) => all.find((p) => (p[0] & 31) === kind);
    if (isKey && !this.buffer && !this.first) {
      const sps = of(7), pps = of(8);
      if (!sps || !pps) return true;
      this.kind = "avc1." + [...sps.subarray(1, 4)].map((b) => b.toString(16).padStart(2, "0")).join("");
      if (!Film.canPlay(this.kind)) return false;
      this.first = beginning(sps, pps, ...this.size);
      this.waiting.push(this.first);
    }
    if (!this.first) return true;
    const gap = this.last === null ? 0 : (ms - this.last) >>> 0;
    this.last = ms;
    if (gap) this.at += Math.min(gap, LONGEST);
    this.came(gap);
    const content = joined(all.filter((p) => ![7, 8, 9].includes(p[0] & 31)).flatMap((p) => [u32(p.length), p]));
    this.waiting.push(piece(++this.number, this.at, LONGEST, isKey, content));
    this.push();
    return !this.video.error;
  }

  /** A picture, `gap` ms after the last one on the goggles. The clocks do not go quite alike: what was the fastest is so for a while. */
  came(gap) {
    const now = performance.now(), late = (this.off ?? 0) + (now - (this.before ?? now)) - gap;
    this.before = now;
    this.early = Math.min(this.early + gap / 1000, late);
    this.off = late;
    this.late = Math.max(late - this.early, this.late * FORGETS);
  }

  /** The goggles show this page in the last picture that came, and in all after it. Empty: another one is on its way. */
  turn(page) { this.pages.push([this.at, page]); }

  /** Which page is seen now: the pictures come a little later than their news. */
  page() {
    const now = this.seen ?? this.video.currentTime * 1000, seen = this.pages.filter(([at]) => at < now);
    this.pages.splice(0, seen.length - 1);
    return seen.at(-1)?.[1] ?? "";
  }

  push() {
    if (this.source.readyState !== "open" || !this.first) return;
    if (!this.buffer) {
      this.buffer = this.source.addSourceBuffer(`video/mp4; codecs="${this.kind}"`);
      this.buffer.addEventListener("updateend", () => { this.follow(); this.push(); });
    }
    if (this.buffer.updating || this.video.error) return;
    const seen = this.video.currentTime, { buffered } = this.buffer;
    if (buffered.length && seen - buffered.start(0) > 2 * KEEP) return this.buffer.remove(0, seen - KEEP);
    if (this.waiting.length) this.buffer.appendBuffer(joined(this.waiting.splice(0)));
  }

  /** Keeps it near the newest picture. */
  follow() {
    const { video, buffer } = this, { buffered } = buffer;
    if (!buffered.length) return;
    const newest = this.at / 1000, behind = newest - video.currentTime;
    if (behind > FAR || behind < -LONGEST / 1000) video.currentTime = newest;
    const speed = 1 + Math.max(-MOST, Math.min(MOST, (behind - Math.min(NEAR + this.late / 1000, MOST_NEAR)) * PULLS));
    if (Math.abs(speed - video.playbackRate) >= STEP) video.playbackRate = Math.round(speed / STEP) * STEP;
    if (video.paused) video.play().catch(() => {});
  }

  end() {
    this.waiting.length = 0;
    if (this.ask) this.video.cancelVideoFrameCallback(this.ask);
    this.video.removeAttribute("src");
    this.video.load();
    URL.revokeObjectURL(this.url);
  }
}
