"use strict";
// The goggles' own web page in a frame, without a network: it asks Home in this page. SPDX-License-Identifier: AGPL-3.0-or-later

const PAGES = { "/": 0, "/settings": 1, "/logs": 2, "/screen": 3, "/mac-app": 4, "/about": 5 }, WEB_SOCKET = "/g/run/home/web.sock", WIDTH = 1920, HEIGHT = 1080;
// nobody else watches a demo, and it is streamed nowhere
const LEFT_OUT = ["/watch", "/streaming"];

/** @param world see world.js  @param data.site the page's own programs and letters  @param follows opens another tab  @param touched somebody
 *  clicks, taps or presses a key in it */
function makeSite(M, world, data, frame, follows, touched) {
  const film = makeFilms(data.clips);
  const given = (at) => M.HEAPU8.slice(at, at + M._site_length());
  const url = (bytes, kind) => URL.createObjectURL(new Blob([bytes], { type: kind }));
  const letters = Object.entries(data.site.letters).map(([name, bytes]) => [name, url(bytes, "font/woff2")]);
  const filter = url(data.site.programs["/private.js"], "text/javascript");
  const pictures = new Map();
  // of the tab Screen while it is open: its canvas. And Home's last picture, and the number of the page that is in it
  let path = "", paper = null, picture = 0, number = "";

  /** One request, as the goggles' web server hands it to Home. A question that may close the connection has a password: any is right.
   *  Who wears the goggles may do everything, as somebody who has logged in */
  function ask(body) {
    const isSure = document.body.classList.contains("wearer");
    const end = body.indexOf("\n"), line = M.lines.call(WEB_SOCKET), text = new TextDecoder();
    if (!line) return Promise.resolve(new Response("Home closed on the goggles", { status: 409 }));
    line.send(new TextEncoder().encode(`${end > 0 ? "proven" : isSure ? "sure" : "change"}\n${body.slice(end + 1)}`));
    line.close();
    return new Promise((done) => {
      let got = "";
      line.onbytes = (bytes) => { got += text.decode(bytes, { stream: true }); };
      line.onend = () => done(new Response(`{"why":"","home":${got || "{}"}}`, { headers: { "Content-Type": "application/json" } }));
    });
  }

  function small(name) {
    const file = `data/home/previews/${name}.tgp`;
    if (!/^[0-9a-f]{16}$/.test(name) || !world.there(file)) return "";
    if (pictures.has(name)) return pictures.get(name);
    const bytes = M.FS.readFile(`${world.root}/${file}`), at = M._malloc(bytes.length);
    M.HEAPU8.set(bytes, at);
    const jpeg = M._site_small(at, bytes.length);
    M._free(at);
    if (jpeg) pictures.set(name, url(given(jpeg), "image/jpeg"));
    return pictures.get(name) ?? "";
  }

  /** `more`: at the end of its head */
  function open(where, more = "") {
    const [to, hash = ""] = where.split("#");
    if (!(to in PAGES)) return;
    [path, paper] = [to, null];
    const html = letters.reduce((all, [name, at]) => all.replaceAll(name, at), new TextDecoder().decode(given(M._site_page(PAGES[to]))));
    const whole = html.replace(/<script src="([^"]+)"><\/script>/g, (_, name) => `<script>${data.site.programs[name]}</script>`)
      .replace(/<a href="([^"]+)"[^>]*>(?:<svg[^>]*>.*?<\/svg>)?<span data-name=[^>]*>[^<]*<\/span><\/a>/g, (link, to) => LEFT_OUT.includes(to) ? "" : link)
      .replace("<head>", `<head><script>const demo = parent.goggles.site; window.fetch = demo.fetch;</script>`).replace("</head>", () => `${more}</head>`);
    frame.onload = () => {
      const page = frame.contentWindow;
      page.document.addEventListener("click", (e) => follow(e, page));
      listenFor(page, touched);
      if (hash) page.location.hash = hash;
      page.focus();
    };
    frame.srcdoc = whole;
  }

  function follow(event, page) {
    const link = event.target.closest?.("a[href]")?.getAttribute("href");
    // what is saved, and what is somewhere else, is the browser's
    if (!link || /^(blob|https?):/.test(link)) return;
    event.preventDefault();
    if (link.startsWith("/f/")) save(link.slice(3), page);
    else if (link.startsWith("#")) page.location.hash = link;
    else follows(link);
  }

  /** A recording, to keep */
  function save(name, page) {
    const href = film(name);
    if (href) Object.assign(page.document.createElement("a"), { href, download: name.slice(name.lastIndexOf("/") + 1) }).click();
  }

  function paint() {
    if (paper && picture) paper.putImageData(new ImageData(new Uint8ClampedArray(M.HEAPU8.buffer, picture, WIDTH * HEIGHT * 4), WIDTH, HEIGHT), 0, 0);
  }

  /** After each of Home's rounds. `at`: its new picture, 0: the same as before */
  function show(at) {
    if (at) { picture = at; paint(); }
    number = world.read("run/home/shown");
  }

  const record = (kind, bytes) => { const all = new Uint8Array(5 + bytes.length); new DataView(all.buffer).setUint32(0, 1 + bytes.length, true); all[4] = kind.charCodeAt(0); all.set(bytes, 5); return all; };

  /** What the goggles send of their screen (os/plugins/airdrop/src/watch.rs): one picture, black, so that the page has its size. The
   *  others need no JPEG, they go straight to its canvas (`show`). Then the number of the page in them, whenever there is another */
  function watch(signal) {
    const page = frame.contentDocument, is_on = () => !signal.aborted && frame.contentDocument === page;
    let has = false, said = "";
    async function pull(to) {
      if (!has) {
        has = true;
        const black = Object.assign(document.createElement("canvas"), { width: WIDTH, height: HEIGHT });
        black.getContext("2d");
        // at once: toBlob waits for a browser with nothing to do, and Home always draws
        const jpeg = Uint8Array.from(atob(black.toDataURL("image/jpeg").split(",")[1]), (c) => c.charCodeAt(0));
        const head = new Uint8Array(6), view = new DataView(head.buffer);
        [WIDTH, HEIGHT, 0].forEach((n, i) => view.setUint16(2 * i, n, true));
        return to.enqueue(record("J", joined(head, jpeg)));
      }
      if (!said && is_on()) {
        paper = page.querySelector("canvas").getContext("2d", { alpha: false });
        paint();
      }
      while (is_on() && said === number) await new Promise(requestAnimationFrame);
      if (!is_on()) return to.close();
      said = number;
      to.enqueue(record("N", ascii(number)));
    }
    // nothing ahead: it is asked for more when the page has shown what it had
    return Promise.resolve(new Response(new ReadableStream({ pull }, { highWaterMark: 0 })));
  }

  function fetch(where, how) {
    if (where === "/settings/ask") return ask(how.body);
    if (where.startsWith("/screen/")) return watch(how.signal);
    return Promise.resolve(new Response("Not in the demo", { status: 409 }));
  }
  return { open, show, small, film, filter, fetch, host: "goggles.local", get path() { return path; } };
}
