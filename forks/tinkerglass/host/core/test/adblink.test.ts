// connectAdb: the host's server is pushed when missing or damaged, used as it is otherwise, root's before it is checked and started.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, chownSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { connectAdb, serverPath } from "../src/adblink.ts";
import type { Device, ShellResult } from "../src/device.ts";
import { ClientMessage, FrameReader, PROTOCOL, Role, ServerMessage, frame, type Pipe } from "../src/link.ts";

const sha = (d: Uint8Array) => createHash("sha256").update(d).digest("hex");

/** Files in a folder of ours and a real shell. Who owns them is made up, as only root can give files away: `roots` lists what
 *  is root's, everything pushed is system's, as adbd leaves it. The server answers the Hello. */
class Goggles implements Device {
  readonly label = "test";
  readonly root = mkdtempSync(join(tmpdir(), "adblink-"));
  readonly roots = join(this.root, "roots");
  pushes = 0;
  started: string[] = [];
  ran: string[] = [];
  /** chown is refused */
  refuses = false;
  /** a program of system's changes ours right after its sum was taken, if it may */
  attacked = false;
  constructor() {
    const tool = (name: string, text: string) => writeFileSync(join(this.root, "bin", name), `#!/bin/sh\nfor p; do :; done\n${text}\n`, { mode: 0o755 });
    mkdirSync(join(this.root, "bin"));
    writeFileSync(this.roots, "");
    tool("chown", `[ -z "$REFUSES" ] && [ "$1 $2" = "-h 0:0" ] && echo "$p" >> "$ROOTS"`);
    tool("stat", `grep -qxF "$p" "$ROOTS" && echo 0 || echo 1000`);
    tool("mv", `/bin/mv "$@" && { grep -vxF "$p" "$ROOTS" > "$ROOTS.new"; /bin/mv "$ROOTS.new" "$ROOTS"; }`);
    tool("sha256sum", `PATH=\${PATH#*:}\nsha256sum "$p"\nd=\${p%/*}\n[ -z "$ATTACKED" ] || for x in "$p" "$d" "\${d%/*}"; do\n` +
      `  grep -qxF "$x" "$ROOTS" || { rm -f "$p"; echo other > "$p"; chmod 755 "$p"; }\ndone`);
  }
  at = (path: string) => join(this.root, path);
  async sh(cmd: string): Promise<ShellResult> {
    const r = spawnSync("sh", ["-c", cmd.replaceAll("'/data/", `'${this.root}/data/`)], { encoding: "utf8", env: { ...process.env,
      PATH: `${this.root}/bin:${process.env.PATH}`, ROOTS: this.roots, REFUSES: this.refuses ? "1" : "", ATTACKED: this.attacked ? "1" : "" } });
    return { out: r.stdout + r.stderr, code: r.status ?? -1 };
  }
  async push(path: string, data: Uint8Array) {
    this.pushes++;
    mkdirSync(dirname(this.at(path)), { recursive: true });
    writeFileSync(this.at(path), data, { mode: 0o644 });
  }
  async pull(): Promise<Uint8Array> { throw new Error("no pull"); }
  async connectServer(cmd: string, ready: string, socket: string): Promise<Pipe> {
    this.started.push(cmd);
    const program = /^'([^']+)' --socket (\S+)$/.exec(cmd);
    assert.equal(program?.[2], socket);
    this.ran.push(sha(readFileSync(this.at(program[1]))));
    assert.equal(ready, `listening ${socket}`);
    assert.match(socket, /^tinkerglass-[0-9a-f]{16}$/);
    const reader = new FrameReader();
    const out: Uint8Array[] = [];
    return {
      async send(d) {
        for (const f of reader.push(d))
          if (ClientMessage.decode(f.payload).body?.$case === "hello")
            out.push(frame(ServerMessage.encode({ body: { $case: "welcome", value: { protocol: PROTOCOL, version: "test" } } }).finish()));
      },
      async recv() { return out.shift() ?? new Promise<Uint8Array>(() => {}); },
      async close() {},
    };
  }
}

const data = Uint8Array.from({ length: 1000 }, (_, i) => i & 0xff);
const server = { data, sha256: sha(data) };
const bin = serverPath(server.sha256), folder = dirname(bin), tmp = dirname(folder);

function goggles() {
  const g = new Goggles(), said: string[] = [];
  after(() => rmSync(g.root, { recursive: true, force: true }));
  return { g, said, connect: async () => (await connectAdb(g, server, Role.CLI, "tg test", (s) => said.push(s))).close() };
}

test("the server is pushed when missing or damaged, and used as it is when intact", async () => {
  const { g, connect } = goggles();
  const holds = () => new Uint8Array(readFileSync(g.at(bin)));

  await connect();
  assert.equal(g.pushes, 1, "missing: pushed");
  assert.deepEqual(holds(), data);
  assert.deepEqual(readdirSync(g.at(folder)), ["tinkerglass_link"], "no upload left under its temporary name");

  await connect();
  assert.equal(g.pushes, 1, "intact: used as it is");
  assert.notEqual(g.started[0].split(" ").pop(), g.started[1].split(" ").pop(), "a new socket name each time");

  writeFileSync(g.at(bin), data.slice(0, 400));
  await connect();
  assert.equal(g.pushes, 2, "cut short: pushed again");
  assert.deepEqual(holds(), data);

  chmodSync(g.at(bin), 0o644);
  await connect();
  assert.equal(g.pushes, 3, "not executable: pushed again");
});

for (const there of [false, true])
  test(`folder and program are root's before the sum counts, so nobody changes the program before its start: ${there ? "there from before, system's" : "just pushed"}`, async () => {
    const { g, said, connect } = goggles();
    if (there) {
      await g.push(bin, data);
      chmodSync(g.at(bin), 0o775);
      chmodSync(g.at(folder), 0o771);
      g.pushes = 0;
    }
    g.attacked = true;
    await connect();
    assert.deepEqual(g.ran, [server.sha256], "what was started is what was checked");
    assert.equal(g.pushes, there ? 0 : 1);
    const roots = readFileSync(g.roots, "utf8").split("\n");
    for (const p of [tmp, folder, bin]) assert.ok(roots.includes(g.at(p)), p);
    assert.deepEqual([folder, bin].map((p) => statSync(g.at(p)).mode & 0o022), [0, 0]);
    assert.deepEqual(said, []);
  });

test("the owner cannot be changed: that is said, and the server starts as before", async () => {
  const { g, said, connect } = goggles();
  g.refuses = true;
  await connect();
  assert.deepEqual(g.ran, [server.sha256]);
  assert.deepEqual(said, [tmp, folder, bin].map((p) => `${g.at(p)} on the goggles could not be given to root: another program could change it`), "each once");
});

for (const [what, path] of [["the folder", folder], ["the program", bin]])
  test(`a link in place of ${what} is refused, and nothing is written through it`, async () => {
    const { g, connect } = goggles();
    mkdirSync(g.at("elsewhere"));
    chmodSync(g.at("elsewhere"), 0o777);
    if (path === folder) writeFileSync(g.at("elsewhere/tinkerglass_link"), data, { mode: 0o755 });
    mkdirSync(dirname(g.at(path)), { recursive: true });
    symlinkSync(g.at("elsewhere"), g.at(path));
    await assert.rejects(connect(), /is a link, which we never make: not used/);
    assert.deepEqual([g.pushes, g.started.length], [0, 0]);
    assert.equal(statSync(g.at("elsewhere")).mode & 0o777, 0o777);
    assert.ok(!readFileSync(g.roots, "utf8").includes("elsewhere"));
  });

test("with the goggles' own owners: system's folder and program become root's", { skip: process.getuid?.() !== 0 && "only root can give files away" }, async () => {
  const { g, said, connect } = goggles();
  for (const t of ["chown", "stat", "mv", "sha256sum"]) rmSync(g.at(`bin/${t}`));
  await g.push(bin, data);
  chmodSync(g.at(bin), 0o755);
  for (const p of [tmp, folder, bin]) chownSync(g.at(p), 1000, 1000);
  await connect();
  assert.equal(g.pushes, 1);
  for (const p of [tmp, folder, bin]) assert.deepEqual([statSync(g.at(p)).uid, statSync(g.at(p)).gid], [0, 0], p);
  assert.deepEqual(said, []);
});
