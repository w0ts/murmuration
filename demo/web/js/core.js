"use strict";
// The core with its services, made up (os/CHANNEL.md), as the simulator's system.py has it. SPDX-License-Identifier: AGPL-3.0-or-later

/** @param {Record<string, {name: string, help: string, settings: object[]}>} info what the services say about themselves (services.json) */
function makeCore(said) {
  const ON = ["network", "airdrop", "share"];
  // no program here makes the receiver's picture alone: nobody sees a word of it then
  const FEED = { share: "feed", airplaytv: "picture" };
  const info = Object.fromEntries(Object.entries(said).map(([key, s]) => [key, { ...s, settings: s.settings.filter((one) => one.key !== FEED[key])
    .map((one) => (key === "share" && one.key === "link" ? { ...one, only_with: [["view", "With password"]] } : one)) }]));
  const services = new Map(Object.keys(info).map((key) => [key, {
    info: info[key], on: ON.includes(key), powerOn: key === "screencast" ? "1" : "0",
    values: Object.fromEntries(info[key].settings.map((s) => [s.key, s.default])),
  }]));
  const rows = { airdrop: ["note\tOpen the address in a browser. User name, password: General, Device. Not encrypted."],
    share: ["row\tlink\tVLC, OBS link", "value\thttp://goggles.local/live/madeupwordxy.mp4", "row\tnew\tNew link", "help\tOld link ends"] };

  function setting(about, now) {
    const [kind, of] = typeof about.kind === "string" ? [about.kind, null] : Object.entries(about.kind)[0];
    const isSecret = Boolean(of?.secret);
    const more = kind === "Choice" ? of.map((c) => `choice\t${c}`) : kind === "Number" ? [`range\t${of.min}\t${of.max}\t${of.step}`] : [];
    return [`setting\t${about.key}\t${isSecret ? "secret" : kind.toLowerCase()}\t${about.label}`, ...(about.help ? [`help\t${about.help}`] : []),
      `value\t${isSecret ? (now ? "set" : "") : now}`, ...more, ...about.only_with.map(([key, values]) => `only_with\t${key}\t${values}`)];
  }

  function status(key, s, phase) {
    if (key === "network" && s.on) return "good\tHotspot\ttinkerglass, 1 device";
    if (key === "airplay" && phase === "on" && s.values.code === "on") return "warning\tCode 4711\tEnter this code on the Mac";
    if (key === "share") return `quiet\t${s.values.view}\t`;
    return "quiet\t\t";
  }

  function state() {
    const all = [...services].flatMap(([key, s]) => {
      const phase = !s.on ? "off" : services.get("network").on || key === "network" ? "on" : "waiting";
      return [`service\t${key}\t${s.info.name}`, `help\t${s.info.help}`, `phase\t${phase}`, `status\t${status(key, s, phase)}`, s.info.follows?.length ? "follows" : `power_on\t${s.powerOn}`,
        ...s.info.settings.flatMap((about) => setting(about, s.values[about.key])), ...(rows[key] ?? [])];
    });
    return `${["state", ...all, "end"].join("\n")}\n`;
  }

  function answer(line) {
    const [number, what, name, a = "", b = ""] = line.split("\t"), s = services.get(name);
    if (!s) return `no\t${number}\tNot in the demo\n`;
    const change = { on: { on: true }, off: { on: false }, power_on: { powerOn: a }, set: { values: { ...s.values, [a]: b } } }[what] ?? {};
    services.set(name, { ...s, ...change });
    return `ok\t${number}\n${state()}`;
  }

  /** @param line Home's end of the socket */
  return function greet(line) {
    const text = new TextEncoder(), words = new TextDecoder();
    let unread = "";
    line.send(text.encode(`tg-core\t1\n${state()}`));
    line.onbytes = (bytes) => {
      const lines = (unread + words.decode(bytes)).split("\n");
      unread = lines.pop();
      for (const one of lines) line.send(text.encode(answer(one)));
    };
  };
}
