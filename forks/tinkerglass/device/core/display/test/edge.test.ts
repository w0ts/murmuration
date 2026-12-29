// edge.h: our panels at the edge of DJI's picture: whose is a button, and when does DJI get the screen back?
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { hostC } from "../../../../host/testing.ts";
import { fileURLToPath } from "node:url";
import { tmpDir } from "../../../../host/leftovers.ts";

const { after, before, test } = hostC;

const HERE = dirname(fileURLToPath(import.meta.url));
const TMP = tmpDir("edge-");
const BIN = join(TMP, "edge");
before(() => {
  execFileSync("cc", ["-O1", "-Wall", "-Wextra", "-Werror", "-std=gnu11", "-fsanitize=address,undefined", "-o", BIN, resolve(HERE, "edge_driver.c")]);
});
after(() => rmSync(TMP, { recursive: true, force: true }));

const drive = (steps: string) => execFileSync(BIN, steps.split(" ")).toString().trim();
const OPEN = "up +100 card +20";

test("a direction opens its panel; closed, the next one opens", () => {
  assert.equal(drive(`${OPEN} ? gone +20 ? right`), "ask:up open back rest ask:right");
});

test("off, or DJI has something else in front: every direction is DJI's", () => {
  for (const s of ["on0", "view0", "taken1", "dialog1"]) assert.equal(drive(`${s} +20 up down left right ok`), "dji dji dji dji dji", s);
});

test("Home gives no sign of life: DJI's after half a second, and what was taken until then is lost, never replayed", () => {
  assert.equal(drive("live0 +480 up +1000 ?"), "ask:up back rest");
  assert.equal(drive("live0 +500 up ok"), "dji dji");
  assert.equal(drive("dead +20 up"), "dji");
  assert.equal(drive("live0 +800 live1 +20 up"), "ask:up", "it goes on");
});

test("the world changed between the button and the worker: the press is lost", () => {
  assert.equal(drive("dialog1 up"), "lost");
  assert.equal(drive("dead up +20 up"), "lost dji");
});

test("the worker hangs: its word counts for 200 ms, then every button is DJI's", () => {
  assert.equal(drive("stuck:200 up"), "ask:up");
  assert.equal(drive("stuck:201 up ok"), "dji dji");
  assert.equal(drive("up stuck:201 down"), "ask:up dji", "asked for");
  assert.equal(drive(`${OPEN} note +20 stuck:201 ok`), "ask:up back dji", "after a warning");
});

test("asked for, and nothing comes: a second, in which directions do nothing; then they are DJI's for ten", () => {
  assert.equal(drive("up +980 down ? +20 ? down up"), "ask:up lost asked back rest dji dji");
  assert.equal(drive("up +1000 +9980 down +20 down"), "ask:up back dji ask:down", "tried again");
  assert.equal(drive("up +1000 +10000 up +1000 up"), "ask:up back ask:up back dji", "and again");
});

test("a panel that opens and never draws: the same, whether its program closes it or not", () => {
  assert.equal(drive("up held1 +1000 held0 +20 ? down"), "ask:up back rest dji");
  assert.equal(drive("up held1 +1000 ? down +20000 down"), "ask:up back off dji dji");
});

test("taken back by OK is no failure: the next direction is ours", () => {
  assert.equal(drive("up held1 +200 ok held0 +20 ? down"), "ask:up dji back rest ask:down");
});

test("two presses in one round: only the first counts", () => {
  assert.equal(drive("up raw:up ?"), "ask:up lost asked");
  assert.equal(drive(`${OPEN} raw:up ?`), "ask:up lost open");
});

test("asked for, and Home falls silent: DJI has the directions back before the second is over", () => {
  assert.equal(drive("live0 +300 up +200 ? up"), "ask:up back rest dji");
});

test("OK or Back meanwhile is DJI's and takes the wish back", () => {
  assert.equal(drive("up +100 ok ? card +20 ?"), "ask:up dji back rest rest");
});

test("DJI's dialog or a new notification: the panel goes at once, stays away, and no button counts for a moment", () => {
  for (const s of ["dialog1", "note"]) {
    assert.equal(drive(`${OPEN} ${s} +20 ? ok up +340 ok +20 ok`), "ask:up back off lost lost lost dji", s);
  }
  assert.equal(drive(`${OPEN} dialog1 +20 dialog0 +2000 ? up`), "ask:up back off dji", "its card is still there");
  assert.equal(drive(`${OPEN} dialog1 +20 dialog0 gone +400 ? up`), "ask:up back rest ask:up");
});

test("they come while it is asked for: the wish goes, and DJI has the buttons at once", () => {
  assert.equal(drive("up +100 dialog1 +20 ok"), "ask:up back dji");
  assert.equal(drive("up +100 note +20 ok"), "ask:up back dji");
});

test("a notification without a panel changes nothing", () => {
  assert.equal(drive("note +20 up"), "ask:up");
});

test("an open panel without a sign of life goes after 1.5 s; dead, at once", () => {
  assert.equal(drive(`${OPEN} live0 +1480 ? +20 ?`), "ask:up open back off");
  assert.equal(drive(`${OPEN} dead +20 ?`), "ask:up back off");
});

test("switched off, or a menu of DJI's comes, while a panel is open: it goes", () => {
  assert.equal(drive(`${OPEN} on0 +20 ? up`), "ask:up back off dji");
  assert.equal(drive(`${OPEN} taken1 +20 ?`), "ask:up back off");
});

test("a card without its first picture holds no buttons, however long it takes", () => {
  assert.equal(drive("shows:1,0,0,0 shows:0,0,0,0"), "0 1", "nobody asked for it here: as ever, unless armed");
  assert.equal(drive("up held1 +100 shows:0,0,0,0 ok"), "ask:up 0 dji back");
  assert.equal(drive("up held1 +1000 ? shows:0,0,0,0 up ok"), "ask:up back off 0 dji dji", "the second is over");
  assert.equal(drive("up held1 +100 ok +20 ? shows:0,0,0,0 card +20 ? shows:0,1,1,1 gone +20 ? up"), "ask:up dji back off 0 off 0 rest ask:up", "it comes after all");
  assert.equal(drive("up held1 +100 card +20 ? shows:1,1,1,1"), "ask:up open 1");
});

test("DJI has the directions for a while, never for longer", () => {
  assert.equal(drive("theirs:0,100 theirs:5000,100 theirs:5000,5000 theirs:9000,100"), "0 1 0 0");
});

test("not too big, and DJI's lower strip free", () => {
  assert.equal(drive("fits:0,0,1920,300 fits:1300,0,620,920 fits:0,620,1920,300"), "1 1 1");
  assert.equal(drive("fits:0,0,1920,1080 fits:0,780,1920,300 fits:0,0,1920,600 fits:-1,0,100,100 fits:0,0,0,10 fits:1900,0,100,100 fits:0,0,2147483647,2"), "0 0 0 0 0 0 0");
});

test("armed: only the panel that was asked for", () => {
  assert.equal(drive("shows:1,1,0,1 shows:0,1,0,0"), "0 1", "any other card: not armed, as ever");
  assert.equal(drive("shows:0,1,1,1"), "0", "an answer to nothing");
  assert.equal(drive("up shows:1,1,1,1 shows:1,1,2,1 shows:1,1,1,0 shows:0,1,1,0"), "ask:up 1 0 0 0");
  assert.equal(drive("up +1000 shows:1,1,1,1"), "ask:up back 0", "too late");
  assert.equal(drive(`${OPEN} dialog1 +20 shows:1,1,1,1`), "ask:up back 0", "sent off");
  assert.equal(drive("on0 shows:1,1,0,0"), "1", "off: as ever");
  assert.equal(drive(`${OPEN} on0 shows:0,1,1,1`), "ask:up 0", "switched off: a panel that is open goes");
});
