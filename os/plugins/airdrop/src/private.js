// Made by private-js.mjs from forks/tinkerglass/host/core/src/private-lines.ts. Change it there
const PRIVATE_LINES = [
    /ssid|psk|associated with|cfg80211_connect|dhcp|dnsmasq|hostapd|hotspot|host[_-]?name/i,
    /\b(?:iphone|ipad|macbook)\b|android-[0-9a-f]{6}/i,
    /password|passphrase|(?<![a-z])(?:pass(?:wd|code)?|pwd|secret)["']?\s{0,3}[:=]/i,
    /(?<![a-z])(?:key|token)["']?\s{0,3}[:=]\s{0,3}(?:["']|(?!\d+(?!\S))[^\s"',;]{8})/i,
    /latitude|longt?itude|gnss|nmea|satellite|svid|ephemeris|home[ _-]?point/i,
    /(?<![a-z])(?:(?:gps|geo|home|drone|craft|aircraft|user|pilot|start|last|pos)[_-]?)(?:lat|lon|lng|long)(?![a-z])/i,
    /(?<![a-z])(?:lat|lon|lng|long)_?(?:deg(?:rees)?|e[67])(?![a-z0-9])/i,
    /(?<![a-z])(?:lat|lon|lng|long)(?![a-z])[^0-9a-z]{1,8}(?:\d{1,3}\.\d{4}|\d{6})/i,
    /(?<![a-z])gps(?![a-z]).*(?:\d\.\d{3}|\d{6})/i,
    /(?<![A-Za-z])G[A-Z](?:GGA|RMC|GLL|GNS|GSV|GSA|VTG|ZDA)(?![A-Za-z])/,
    /(?<![\d.])\d{1,3}\.\d{4,}(?![\d.])[^\d\r\n]{1,8}\d{1,3}\.\d{4,}(?![\d.])/,
    /\d\s?(?:\u00b0|\u00ba|deg)\s?\d{1,2}(?:\.\d+)?\s?(?:['\u2019\u2032]|m(?:in)?(?![a-z]))/i,
    /(?<![\w.:-])-?\d{8,10}\s{0,2}[,;/|\s]\s{0,2}-?\d{8,10}(?![\w.:])/,
    /nearly full: .* is deleted|no subtitles for /,
    /(?<![0-9a-z])(?=(?:\d\d ){0,5}(?:\d[a-f]|[a-f][0-9a-f]))(?:[0-9a-f]{2} ){5}[0-9a-f]{2}(?![0-9a-z])/i,
    /^\s{0,8}(?:[0-9a-f]{16}(?: [0-9a-f]{16}){2}|[0-9a-f]{8}(?: [0-9a-f]{8}){4})(?![0-9a-f])/,
];
const HARDWARE_ADDRESS_RE = /(?<![0-9a-z])[0-9a-f]{2}([:_.-])[0-9a-f]{2}(?:\1[0-9a-f]{2}){4}(?![0-9a-z])/gi;
const BARE_HARDWARE_ADDRESS_RE = /(mac(?:_?addr(?:ess)?)?["'\])]{0,2}\s{0,3}[:=]\s{0,3}["'[]?)[0-9a-f]{12}(?![0-9a-z])/gi;
const ONLY_HARDWARE_ADDRESS_RE = /(?<![0-9a-z])(?<![0-9a-f]{4}-)(?=\d*[a-f])[0-9a-f]{12}(?![0-9a-z])/gi;
const DOTTED_HARDWARE_ADDRESS_RE = /(?<![0-9a-z.])[0-9a-f]{4}\.[0-9a-f]{4}\.[0-9a-f]{4}(?![0-9a-z]|\.[0-9a-z])/gi;
const NO_ADDRESS = "xx:xx:xx:xx:xx:xx";
const OCTET = "(?:25[0-5]|2[0-4]\\d|1\\d\\d|[1-9]?\\d)";
const IPV4_RE = new RegExp(`(?<![\\d.])${OCTET}(?:\\.${OCTET}){3}(?!\\.?\\d)`, "g");
const COMMON_IPV4_RE = /^(?:127\.|0\.0\.0\.0$|255\.)/;
const NO_IPV4 = "x.x.x.x";
const IPV6_RE = /(?<![0-9a-z:])(?:fe[89ab][0-9a-f]|f[cd][0-9a-f]{2}|2[0-9a-f]{3}):(?=:|[0-9a-f:]*::|(?:[0-9a-f]{1,4}:){3})[0-9a-f:]+/gi;
const NO_IPV6 = "x::x";
const NAMED_SERIAL_RE = /((?<![0-9a-z])(?:[\w.]*serial(?:[ _-]?(?:no|num|number))?|(?:[\w.]*[_.])?s\/?n)["'\])]{0,2}(?:\s{0,3}[:=]\s{0,3}|\s{1,40})["'[]?)(?=[a-z_-]*\d)[0-9a-z][0-9a-z_-]{5,}/gi;
const SERIAL_RE = /(?<![0-9A-Za-z])(?!\d{8}T\d{4,6}Z?(?![0-9A-Za-z]))(?=\d*[A-Z])(?=(?:[A-Z]*\d){4})[0-9A-Z]{10,20}(?![0-9A-Za-z])/g;
const AIRCRAFT_RE = /(?<![0-9a-z])1581f[0-9a-z]{5,20}(?![0-9a-z])/gi;
const SMALL_SERIAL_RE = /(?<![0-9A-Za-z])(?!0x)(?=[0-9a-z]*[g-z])(?=(?:[a-z]*\d){4})[0-9a-z]{14,20}(?![0-9A-Za-z])/g;
const RECORDING_RE = /(?<!\d)(\d{4}-\d\d-\d\d \d\d-\d\d) [^\r\n"/|]+/g;
export const LEFT_OUT = "(left out)";
const NEWLINE = 0x0a;
const LINE_MAX = 64 * 1024;
const OVERLAP = 512;
const KNOWN_LONG = 4;
const COMMON = new Set(["goggles", "tinkerglass", "dji", "analog", "hdzero", "fpvos", "raven", "none"]);
const enc = new TextEncoder();
const dec = new TextDecoder();
function escaped(value) {
    return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
function forms(name) {
    const quoted = name.replace(/["\\]/g, "\\$&");
    const bytes = [...quoted].map((c) => (c < "\x7f" ? c : [...enc.encode(c)].map((b) => `\\x${b.toString(16).padStart(2, "0")}`).join(""))).join("");
    const hex = name.length >= KNOWN_LONG ? [...enc.encode(name)].map((b) => b.toString(16).padStart(2, "0")).join("") : name;
    return [name, quoted, JSON.stringify(name).slice(1, -1), bytes, hex];
}
function finder(names, flags) {
    const all = [...new Set(names.flatMap(forms))].sort((a, b) => b.length - a.length);
    return all.length > 0 ? new RegExp(`(?<![0-9A-Za-z])(?:${all.map(escaped).join("|")})(?![0-9A-Za-z])`, flags) : null;
}
export class Known {
    #long;
    #short;
    constructor(values = []) {
        const all = [...values].map((v) => v.trim()).filter((v) => v.length > 1 && !/^\d{1,3}$/.test(v) && !COMMON.has(v.toLowerCase()));
        this.#long = finder(all.filter((v) => v.length >= KNOWN_LONG), "gi");
        this.#short = finder(all.filter((v) => v.length < KNOWN_LONG), "g");
    }
    hide(text) {
        const known = this.#long ? text.replace(this.#long, LEFT_OUT) : text;
        return (this.#short ? known.replace(this.#short, LEFT_OUT) : known)
            .replace(RECORDING_RE, `$1 ${LEFT_OUT}`)
            .replace(HARDWARE_ADDRESS_RE, NO_ADDRESS)
            .replace(BARE_HARDWARE_ADDRESS_RE, `$1${NO_ADDRESS}`)
            .replace(ONLY_HARDWARE_ADDRESS_RE, NO_ADDRESS)
            .replace(DOTTED_HARDWARE_ADDRESS_RE, NO_ADDRESS)
            .replace(IPV4_RE, (a) => (COMMON_IPV4_RE.test(a) ? a : NO_IPV4))
            .replace(IPV6_RE, NO_IPV6)
            .replace(NAMED_SERIAL_RE, `$1${LEFT_OUT}`)
            .replace(SERIAL_RE, LEFT_OUT)
            .replace(AIRCRAFT_RE, LEFT_OUT)
            .replace(SMALL_SERIAL_RE, LEFT_OUT);
    }
}
const NOTHING_KNOWN = new Known();
export class PrivateLines {
    dropped = 0;
    #rest = new Uint8Array(0);
    #dropping = false;
    #before = "";
    #known;
    constructor(known = NOTHING_KNOWN) {
        this.#known = known;
    }
    push(chunk) {
        const data = join([this.#rest, chunk]);
        let end = data.lastIndexOf(NEWLINE) + 1;
        if (data.length - end > LINE_MAX)
            end = betweenWords(data);
        this.#rest = data.slice(end);
        return this.#clean(data.subarray(0, end));
    }
    end() {
        const rest = this.#rest;
        this.#rest = new Uint8Array(0);
        return this.#clean(rest);
    }
    #clean(data) {
        const kept = [];
        for (let from = 0; from < data.length;) {
            const newline = data.indexOf(NEWLINE, from);
            const line = data.subarray(from, newline < 0 ? data.length : newline + 1);
            from += line.length;
            const text = dec.decode(line);
            const isPart = this.#before !== "";
            const seen = this.#before + text;
            const drops = this.#dropping || isPrivateLine(seen) || (isPart && this.#known.hide(seen) !== seen);
            if (drops && !this.#dropping)
                this.dropped++;
            this.#dropping = drops && newline < 0;
            this.#before = "";
            if (drops)
                continue;
            const without = this.#known.hide(text);
            if (newline < 0)
                this.#before = without.slice(-OVERLAP);
            kept.push(without === text ? line : enc.encode(without));
        }
        return join(kept);
    }
}
export function withoutPrivateLines(text, known) {
    const lines = new PrivateLines(known);
    const parts = [lines.push(enc.encode(text)), lines.end()];
    return { text: dec.decode(join(parts)), dropped: lines.dropped };
}
export function withoutPrivate(value, known) {
    if (typeof value === "string") {
        const { text, dropped } = withoutPrivateLines(value, known);
        return (dropped > 0 && text.trim() === "" ? LEFT_OUT : text);
    }
    if (Array.isArray(value))
        return value.map((v) => withoutPrivate(v, known));
    if (value !== null && typeof value === "object") {
        return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, withoutPrivate(v, known)]));
    }
    return value;
}
const SAMPLE = 64 * 1024;
const TEXT_SHARE = 0.95;
export function looksLikeText(chunk) {
    const text = dec.decode(chunk.subarray(0, SAMPLE)).replaceAll("\0", "");
    let bad = 0;
    for (const c of text) {
        const code = c.codePointAt(0);
        if (c === "\ufffd" || (code < 0x20 && code !== 0x1b && (code < 0x09 || code > 0x0d)) || (code >= 0x7f && code < 0xa0))
            bad++;
    }
    return bad <= text.length * (1 - TEXT_SHARE);
}
function isPrivateLine(text) {
    return PRIVATE_LINES.some((re) => re.test(text));
}
function betweenWords(data) {
    const isWord = (b) => (b >= 0x30 && b <= 0x3a) || (b >= 0x41 && b <= 0x5a) || (b >= 0x61 && b <= 0x7a) || b === 0x2d || b === 0x2e || b === 0x5f || b >= 0x80;
    for (let at = data.length; at > data.length - OVERLAP; at--)
        if (!isWord(data[at - 1]))
            return at;
    return data.length;
}
function join(parts) {
    const full = parts.filter((p) => p.length > 0);
    if (full.length === 1)
        return full[0];
    const all = new Uint8Array(full.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const part of full) {
        all.set(part, at);
        at += part.length;
    }
    return all;
}
