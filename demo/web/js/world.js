"use strict";
// The goggles around Home, made up: their files in memory, a card, drones, receivers. Nothing here is of a real person or device.
// SPDX-License-Identifier: AGPL-3.0-or-later

const ROOT = "/g", BOOT = "00000000-demo-4000-8000-000000000000", CORE = "/g/core.sock";
const DAY = 86_400;
const DRONES = "resume=0\ncraft=none||Kestrel\ncraft=analog|R5|Swift 75\ncraft=fpvos|CH 15|Martin\ncraft=open_ofdm|R1|Merlin\n";
/** Days ago, seconds */
const CLIPS = [[31, 75], [31, 212], [27, 143], [27, 58], [27, 305], [22, 96], [22, 264], [18, 181], [18, 47], [15, 333], [13, 119], [13, 88], [9, 52], [9, 187], [6, 34], [4, 241], [4, 396], [1, 128], [0, 520]];
const RATE = 60, SCALE = 60_000, BYTES_A_SECOND = 5_000_000;

const environment = {
  TG_ROOT: ROOT, TG_RUN_ROOT: `${ROOT}/tg`, TG_UI_FONTS: "/fonts", HOME_ROOT: ROOT, HOME_BOOT: `${ROOT}/boot_id`, HOME_CARD: `${ROOT}/DCIM`,
  HOME_PLAYER: `${ROOT}/home_player`, HOME_CORE: CORE, HOME_HIDES: "1",
};

const ascii = (text) => Uint8Array.from(text, (c) => c.charCodeAt(0));
const joined = (...parts) => {
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  parts.reduce((at, p) => { all.set(p, at); return at + p.length; }, 0);
  return all;
};
const big = (...numbers) => { const b = new Uint8Array(numbers.length * 4), v = new DataView(b.buffer); numbers.forEach((n, i) => v.setUint32(i * 4, n)); return b; };
const zeros = (n) => new Uint8Array(n);
/** One of a movie's boxes */
const box = (kind, ...inside) => { const all = joined(...inside); return joined(big(all.length + 8), ascii(kind), all); };

// ---- a recording: a real index, and nothing where the pictures would be ----

function movieIndex(seconds) {
  const frames = seconds * RATE, ticks = seconds * SCALE;
  const entry = box("avc1", zeros(6), Uint8Array.of(0, 1), zeros(16), big((1920 << 16) | 1080), zeros(50));
  const table = box("stbl", box("stsd", zeros(4), big(1), entry), box("stts", zeros(4), big(1, frames, SCALE / RATE)), box("stsz", zeros(4), big(100, frames)));
  const media = box("mdia", box("mdhd", zeros(12), big(SCALE, ticks), zeros(4)), box("hdlr", zeros(8), ascii("vide"), zeros(13)), box("minf", table));
  return box("moov", box("mvhd", zeros(12), big(SCALE, ticks), zeros(80)), box("trak", media));
}

/** A file that is mostly nothing takes no memory. `pieces`: [where, bytes] */
function putHollow(FS, path, size, pieces, when) {
  const node = FS.create(path, 0o644);
  node.usedBytes = size;
  node.mtime = node.ctime = when * 1000;
  node.stream_ops = {
    ...node.stream_ops,
    read(stream, to, at, room, from) {
      const n = Math.max(0, Math.min(room, size - from));
      to.fill(0, at, at + n);
      for (const [where, bytes] of pieces) {
        const first = Math.max(where, from), last = Math.min(where + bytes.length, from + n);
        if (first < last) to.set(bytes.subarray(first - where, last - where), at + first - from);
      }
      return n;
    },
  };
}

// ---- its pictures: a flight, computed (web/c/scene.c) ----

const LOOKS = PACKED.clips.films.length, KEY_MS = PACKED.clips.key / PACKED.clips.rate * 1000, LOOP_MS = PACKED.clips.films[0].sizes.length / PACKED.clips.rate * 1000;
/** Which flight that recording is, from where in it, and how long. Null: there is no such recording */
function clipOf(name) {
  const i = Number(name.match(/DJI_(\d{4})\.MOV$/)?.[1]) - 101;
  return CLIPS[i] ? { look: i % LOOKS, from: Math.floor(i / LOOKS) * KEY_MS % LOOP_MS, seconds: CLIPS[i][1] } : null;
}

function smallOf(M, { look, from }) {
  const at = M._page_small(look, from);
  return M.HEAPU8.slice(at, at + M._page_small_size());
}

/** As rust/home/src/previews.rs names it */
function smallName(name, when, size) {
  const number = (n) => { const b = zeros(8); new DataView(b.buffer).setBigInt64(0, BigInt(n), true); return b; };
  let sum = 0xcbf29ce484222325n;
  for (const byte of joined(ascii(name), zeros(1), number(when), number(size))) sum = ((sum ^ BigInt(byte)) * 0x100000001b3n) & 0xffffffffffffffffn;
  return `${sum.toString(16).padStart(16, "0")}.tgp`;
}

function putCard(M, put) {
  const { FS } = M;
  const noon = Math.floor(Date.now() / 1000 / DAY) * DAY + 9 * 3600;
  CLIPS.forEach(([ago, seconds], i) => {
    const name = `100MEDIA/DJI_${String(i + 101).padStart(4, "0")}.MOV`, body = seconds * BYTES_A_SECOND;
    const when = Math.min(noon - ago * DAY + i * 1500, Math.floor(Date.now() / 1000) - 900);
    const head = joined(big(16), ascii("ftypqt  "), zeros(4), big(1), ascii("mdat"), big(Math.floor((body + 16) / 2 ** 32), (body + 16) >>> 0));
    const index = movieIndex(seconds), size = head.length + body + index.length;
    FS.mkdirTree(`${ROOT}/DCIM/100MEDIA`);
    putHollow(FS, `${ROOT}/DCIM/${name}`, size, [[0, head], [head.length + body, index]], when);
    put(`data/home/previews/${smallName(name, when, size)}`, smallOf(M, clipOf(name)));
  });
}

// ---- everything else ----

const stamp = (ago) => new Date(Date.now() - ago * 1000).toISOString();
const files = (version) => ({
  "proc/uptime": "4980.12 9000.00\n",
  "proc/loadavg": "3.20 2.90 2.10 2/900 1234\n",
  "proc/meminfo": "MemTotal:        2000000 kB\nMemFree:          300000 kB\nMemAvailable:     820000 kB\nSwapTotal:        152572 kB\nSwapFree:         152572 kB\n",
  "proc/mounts": "/dev/block/vold/public:179,1 /mnt/media_rw/sdcard0 exfat rw 0 0\n",
  "mnt/media_rw/sdcard0/.card": "",
  "sys/devices/platform/soc/f8100000.apb/f8046000.omc/start": "1\n",
  "sys/devices/platform/soc/f8100000.apb/f8046000.omc/temp0": "51200\n",
  "sys/devices/platform/soc/f8100000.apb/f8046000.omc/temp1": "54800\n",
  "data/tinkerglass/run/session": `mode=boot tgd=1 ui=42 started=1 healthy=1 dir=/vendor/tinkerglass/v version=${version}\n`,
  "data/tinkerglass/run/health": "pid=42 loaded=11 expected=11 frames=900 t=60\n",
  "data/tinkerglass/state/last_boot": `${stamp(4980)} healthy after 9 s\n`,
  "data/tinkerglass/log/tinkerglass.log": `${stamp(4980)} I tgd[310] hub started (pid 322)\n${stamp(3600)} I core.menu[3073] launch request: backpack.0 (1 arg)\n${stamp(3590)} I backpack[3501] no backpack at the USB port\n`,
  "blackbox/system/system.log": "DUSS7F  : 1,10,real_soc:78,bat_on_charge:0,temperature:250,\nrf_temperature_group, 0<-> 480\nfan capture cnt[90] rpm[5400] target[45]\n",
  boot_id: `${BOOT}\n`,
  // the front cameras are there whenever Home asks
  "run/display/cameras": "",
  "data/home/aircraft": DRONES,
  // receivers.c says it again and again, with the time: an old word is none
  "dji.words": `boot=${BOOT}\npid=42\nlinked=0\narmed=-1\nlost=0\nlosses=0\ntype=0\naircraft=\nsignal=0\nheard=1\n`,
  "run/radio/seen.dji": `boot=${BOOT} seq=0 source=none\nend=nothing listened_ms=0\n`,
  "run/radio/given": `boot=${BOOT}\nbuzzer=ok\n`,
});
const FOLDERS = ["tg/display", "data/tinkerglass/run/display", "data/tinkerglass/run/menu", "tmp", "run/radio", "run/home", "data/open_ofdm", "data/analog", "run/twotoz_analog", "run/fpvos", "run/open_ofdm"];

/** @param data what the build has put into the page: fonts, the index, menu and settings of what is installed, the services */
function makeWorld(M, data) {
  const { FS } = M, there = (name) => FS.analyzePath(`${ROOT}/${name}`).exists;
  const put = (name, what) => { const path = `${ROOT}/${name}`; FS.mkdirTree(path.slice(0, path.lastIndexOf("/"))); FS.writeFile(path, what); };
  const read = (name) => (there(name) ? FS.readFile(`${ROOT}/${name}`, { encoding: "utf8" }) : "");
  const field = (text, key) => text.split("\n").find((l) => l.startsWith(`${key}=`))?.slice(key.length + 1) ?? "";

  FS.mkdirTree("/fonts");
  for (const [name, bytes] of Object.entries(data.fonts)) FS.writeFile(`/fonts/${name}`, bytes);
  for (const name of FOLDERS) FS.mkdirTree(`${ROOT}/${name}`);
  for (const [name, text] of Object.entries(files(data.version))) put(name, text);
  for (const [name, text] of Object.entries(data.installed)) put(`vendor/tinkerglass/current/${name}`, text);
  putCard(M, put);
  M.lines.serve(CORE, makeCore(data.services));

  /** A lock that a program on the goggles holds. For M._page_let_go() */
  function hold(name) {
    const path = M.stringToNewUTF8(name), held = M._page_hold(path);
    M._free(path);
    return held;
  }
  // these run on the goggles: their locks are held
  M.held = ["session.lock", "hub/hub.lock", "link/link.lock"].map((name) => {
    put(`data/tinkerglass/run/${name}`, "");
    hold(`${ROOT}/data/tinkerglass/run/${name}`);
    return name;
  });
  const [root, boot] = [ROOT, `${ROOT}/boot_id`].map((text) => M.stringToNewUTF8(text));
  M._receivers_begin(root, boot);

  /** What the radio shows now: "" none, "picture" or "noise" */
  function air() {
    const status = read("run/radio/status");
    return status ? (field(status, "video") === "1" ? "picture" : "noise") : "";
  }

  /** The processor's times, and what a receiver knows of its link, for Home's strip */
  function signs(now) {
    // busy, and idle: about a third of the processor's time
    put("proc/stat", `cpu ${Math.floor(now / 30 + 40 * Math.sin(now / 9000))} 0 0 ${Math.floor(now / 15)} 0 0 0 0\n`);
    const status = read("run/radio/status"), source = field(status, "source");
    if (!source) return;
    const good = field(status, "video") === "1", swing = Math.round(4 * Math.sin(now / 1700));
    const more = source === "fpvos" ? `kbps=${38_000 + swing * 700}\nlatency=${24 + (swing > 2)}\n` : `db=${good ? -52 + swing : -94}\n`;
    put("run/radio/signs.new", `source=${source}\nchannel=${field(status, "channel")}\nlink=${good ? 4 : 0}\n${more}at=${Math.floor(now)}\n`);
    FS.rename(`${ROOT}/run/radio/signs.new`, `${ROOT}/run/radio/signs`);
  }

  return { put, read, there, air, signs, hold, root: ROOT };
}
