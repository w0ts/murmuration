import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { createReadStream, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { test } from "node:test";
import { strFromU8, unzipSync } from "fflate";
import { tmpDir } from "../../leftovers.ts";
import { device } from "../src/contract.ts";
import { collectDiagnostics, type DiagnosticsSummary } from "../src/diagnostics.ts";
import { looksLikeText, PrivateLines, withoutPrivateLines } from "../src/private-lines.ts";
import { FakeGoggles } from "./fake.ts";

function snapshotTree(dir: string, base = dir): Record<string, string> {
  const out: Record<string, string> = {};
  for (const name of readdirSync(dir).sort()) {
    const full = join(dir, name);
    const rel = relative(base, full);
    const st = statSync(full);
    if (st.isDirectory()) Object.assign(out, snapshotTree(full, base));
    else out[rel] = `${st.size}:${st.mtimeMs}`;
  }
  return out;
}

class DiagnosticsFake extends FakeGoggles {
  override async sh(cmd: string) {
    if (cmd === "getprop 2>/dev/null") {
      const fakeGetprop = [
        "[ro.product.device]: [e3t_zv902]",
        "[ro.dji.build.version]: [10.00.67.17]",
        "[ro.serialno]: [TEST_SERIAL_123]",
        "[ro.boot.serialno]: [TEST_BOOT_SERIAL]",
        "[ro.boot.wifimac]: [AA:BB:CC:DD:EE:FF]",
        "[init.svc.dji_glasses]: [running]",
      ].join("\n");
      return { out: `${fakeGetprop}\n`, code: 0 };
    }
    if (cmd.includes("@@PROD_DEVICE")) {
      return super.sh(
        cmd
          .replace("getprop ro.product.device 2>/dev/null || true", "echo e3t_zv902")
          .replace("getprop ro.dji.build.version 2>/dev/null || true", "echo 10.00.67.17"),
      );
    }
    const r = spawnSync("sh", ["-c", this.map(cmd.replace("$(pidof dji_glasses)", "4242"))], {
      env: this.shellEnv(),
      encoding: "utf8",
      timeout: 30000,
      maxBuffer: 16 << 20,
    });
    return { out: (r.stdout ?? "") + (r.stderr ?? ""), code: r.status ?? -1 };
  }

  override async pullStream(path: string, onChunk: (chunk: Uint8Array) => void | Promise<void>) {
    for await (const chunk of createReadStream(this.root + path, { highWaterMark: 128 * 1024 })) {
      const b = chunk as Buffer;
      await onChunk(new Uint8Array(b.buffer, b.byteOffset, b.byteLength));
    }
  }
}

/** A text of so many bytes. */
function noise(bytes: number): string {
  return randomBytes(bytes).toString("base64").replace(/.{80}/g, "$&\n").slice(0, bytes);
}

function populateRoot(root: string): { bigLogBytes: number } {
  mkdirSync(join(root, "vendor/tinkerglass/v0.5.0-abcd1234/manifests"), { recursive: true });
  mkdirSync(join(root, "vendor/lib64"), { recursive: true });
  mkdirSync(join(root, "vendor/etc/init"), { recursive: true });
  mkdirSync(join(root, "data/tinkerglass/log"), { recursive: true });
  mkdirSync(join(root, "data/tinkerglass/state"), { recursive: true });
  mkdirSync(join(root, "data/tinkerglass/config"), { recursive: true });
  mkdirSync(join(root, "data/tinkerglass/run/pcdisplay"), { recursive: true });
  mkdirSync(join(root, "data/helmi/log"), { recursive: true });
  mkdirSync(join(root, "data/helmi/current"), { recursive: true });
  mkdirSync(join(root, "data/tombstones"), { recursive: true });
  mkdirSync(join(root, "blackbox/info"), { recursive: true });
  mkdirSync(join(root, "blackbox/system/crash_log"), { recursive: true });
  mkdirSync(join(root, "blackbox/system/pstore"), { recursive: true });
  mkdirSync(join(root, "blackbox/system/coredump"), { recursive: true });
  mkdirSync(join(root, "blackbox/camera/log"), { recursive: true });
  mkdirSync(join(root, "blackbox/flight0166/sdrs"), { recursive: true });
  mkdirSync(join(root, "blackbox/flight0167/sdrs"), { recursive: true });
  mkdirSync(join(root, "blackbox/flight_record"), { recursive: true });
  mkdirSync(join(root, "cache/upgrade_test"), { recursive: true });

  mkdirSync(join(root, "sys/fs/selinux"), { recursive: true });
  writeFileSync(join(root, "sys/fs/selinux/enforce"), "0");   // as the kernel gives it: no newline

  writeFileSync(join(root, "vendor/default.prop"), "ro.vndk.version=28\n");
  writeFileSync(join(root, "vendor/build.prop"), "ro.vendor.build.id=test\n");
  writeFileSync(join(root, "vendor/lib64/gps.default.so"), "stock");
  writeFileSync(join(root, "vendor/etc/init/persist_adb.rc"), "service persist_adb\n");
  writeFileSync(join(root, "vendor/tinkerglass/boot.rc"), "service tinkerglass_boot\n");
  writeFileSync(join(root, "vendor/tinkerglass/v0.5.0-abcd1234/index"), "version 0.5.0\n");
  writeFileSync(join(root, "vendor/tinkerglass/v0.5.0-abcd1234/manifests/demo.json"), '{"id":"demo"}\n');
  symlinkSync("v0.5.0-abcd1234", join(root, "vendor/tinkerglass/current"));

  writeFileSync(join(root, "data/tinkerglass/log/tinkerglass.log"), "2026-12-21 I tgd[1] ok\n");
  writeFileSync(join(root, "data/tinkerglass/state/armed"), "");
  writeFileSync(join(root, "data/tinkerglass/state/attempts"), "0\n");
  writeFileSync(join(root, "data/tinkerglass/state/last_boot"), "ok\n");
  writeFileSync(join(root, "data/tinkerglass/config/network.conf"), "psk=super-secret-password\n");
  writeFileSync(join(root, "data/tinkerglass/run/pcdisplay/bridge.log"), "bridge started\n");
  writeFileSync(join(root, "data/helmi/log/helmid.log"), "helmid started\n");
  writeFileSync(join(root, "data/tombstones/tombstone_00"), "tombstone data\n");

  writeFileSync(join(root, "blackbox/info/boot_list.json"), '{"boot_list":[]}\n');
  writeFileSync(join(root, "blackbox/system/lk_log_0.log"), "lk boot ok\n");
  writeFileSync(join(root, "blackbox/system/kmsg.log"), "kernel ok\n");
  writeFileSync(join(root, "blackbox/system/pstore/console-ramoops-0"), "ramoops data\n");
  writeFileSync(join(root, "blackbox/system/crash_log/crash1.txt"), "crash detail\n");
  writeFileSync(join(root, "blackbox/system/coredump/core.tar.gz"), "fake-gzip-bytes");
  writeFileSync(join(root, "blackbox/camera/log/cam.log.1"), "cam ok\n");
  writeFileSync(join(root, "blackbox/flight_latest"), "167");
  writeFileSync(join(root, "blackbox/flight0166/sdrs/SDRUART-0166-01.log"), "old flight uart\n");
  writeFileSync(join(root, "blackbox/flight0167/sdrs/SDRUART-0167-01.log"), "sdruart ok\n");
  writeFileSync(join(root, "blackbox/flight0167/sdrs/S2Whole-0167-01.log"), "s2whole radio dump\n");
  writeFileSync(join(root, "blackbox/flight_record/DJIFlightRecord_test.txt"), "flight record\n");

  mkdirSync(join(root, "blackbox/flight0099/diag"), { recursive: true });
  writeFileSync(join(root, "blackbox/flight0099/diag/old.log"), "two flights back\n");
  mkdirSync(join(root, "blackbox/flight0166/diag"), { recursive: true });
  writeFileSync(join(root, "blackbox/flight0166/diag/diag.log"), "before the restart\n");
  mkdirSync(join(root, "proc/4242"), { recursive: true });
  writeFileSync(join(root, "proc/4242/maps"), "7f00-7f01 r-xp 0 0 0 /vendor/tinkerglass/current/lib/loader.so\n");
  mkdirSync(join(root, "config/usb_gadget/g1"), { recursive: true });
  writeFileSync(join(root, "config/usb_gadget/g1/UDC"), "f9100000.usb\n");
  mkdirSync(join(root, "cache/recovery"), { recursive: true });
  writeFileSync(join(root, "cache/recovery/last_log"), "update ok\n");
  writeFileSync(join(root, "cache/upgrade_info"), "info\n");

  // > 4 MiB system.log to confirm streaming mode preserves it completely without truncation
  const bigContent = ("X".repeat(1023) + "\n").repeat(4300) + "TAIL_MARKER\n";
  writeFileSync(join(root, "blackbox/system/system.log"), bigContent);

  writeFileSync(
    join(root, "cache/upgrade_test/UP_INFO_BLK_UP_TEST_SAVED_CMD"),
    "/system/bin/setprop ctl.loadrc /vendor/tinkerglass/boot.rc; /system/bin/setprop dji.x 1; : upgrade_test",
  );
  return { bigLogBytes: bigContent.length };
}

test("collectDiagnostics default mode streams full /blackbox/system without truncation", async () => {
  const base = tmpDir("diagnostics-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    const { bigLogBytes } = populateRoot(root);
    const fake = new DiagnosticsFake(root);
    const before = snapshotTree(root);
    const res = await collectDiagnostics(fake, { client: "test 0.5.0", platform: "linux", host: ["started"] });

    assert.deepEqual(snapshotTree(root), before, "diagnostics must not create or modify any file on the goggles");
    assert.match(res.filename, /^tinkerglass-diagnostics-\d{8}-\d{6}\.zip$/);
    assert.ok(res.zip !== null);
    assert.equal(res.archiveBytes, res.zip.length);

    const entries = unzipSync(res.zip);
    assert.ok(entries["summary.json"]);
    assert.ok(entries["system/props.txt"]);
    assert.ok(entries["system/vendor-default.prop"]);
    assert.ok(entries["system/vendor-build.prop"]);
    assert.ok(entries["listings/vendor.txt"]);
    assert.ok(entries["listings/data-tinkerglass.txt"]);
    assert.ok(entries["listings/data.txt"]);
    assert.ok(entries["listings/blackbox.txt"]);
    assert.ok(entries["listings/cache.txt"]);
    assert.ok(entries["tinkerglass/log/tinkerglass.log"]);
    assert.ok(entries["tinkerglass/run/pcdisplay/bridge.log"]);
    assert.ok(entries["tinkerglass/current/manifests/demo.json"]);
    assert.ok(entries["other-mods/vendor-etc-init/persist_adb.rc"]);
    assert.ok(entries["other-mods/helmi/log/helmid.log"]);
    assert.ok(entries["android/tombstones/tombstone_00"]);
    assert.ok(entries["blackbox/info/boot_list.json"]);
    assert.ok(entries["blackbox/system/lk_log_0.log"]);
    assert.ok(entries["blackbox/system/kmsg.log"]);
    assert.ok(entries["blackbox/system/pstore/console-ramoops-0"]);
    assert.ok(entries["blackbox/system/crash_log/crash1.txt"]);
    assert.ok(!entries["blackbox/system/coredump/core.tar.gz"], "memory may hold a password");
    assert.ok(entries["blackbox/system/system.log"]);
    assert.ok(entries["blackbox/camera/log/cam.log.1"]);
    assert.ok(entries["blackbox/flight-latest/sdrs/SDRUART-0167-01.log"]);

    // All properties, but for who the goggles are
    const propsText = strFromU8(entries["system/props.txt"]);
    assert.match(propsText, /ro\.product\.device/);
    assert.match(propsText, /^\[ro\.serialno\]: \[\(left out\)\]$/m);
    assert.match(propsText, /^\[init\.svc\.dji_glasses\]: \[running\]$/m);

    // Full >4 MiB system.log with zero truncation
    assert.equal(entries["blackbox/system/system.log"].length, bigLogBytes);
    assert.match(strFromU8(entries["blackbox/system/system.log"]), /TAIL_MARKER\n$/);
    const sysEntry = res.summary.collected.find((c) => c.archivePath === "blackbox/system/system.log");
    assert.equal(sysEntry?.truncated, false);

    // Default mode still skips heavy flight dumps and flight_record
    assert.ok(!Object.keys(entries).some((k) => k.includes("S2Whole")));
    assert.ok(!Object.keys(entries).some((k) => k.includes("DJIFlightRecord")));
    assert.ok(!Object.keys(entries).some((k) => k.endsWith("old.log")), "only the latest and the previous flight");

    // The flight before a restart, the installed files' checksums, DJI's app and the USB state
    assert.equal(strFromU8(entries["blackbox/flight-previous/diag/diag.log"]), "before the restart\n");
    assert.ok(entries["blackbox/flight-previous/sdrs/SDRUART-0166-01.log"]);
    assert.match(strFromU8(entries["tinkerglass/sha256.txt"]), /^[0-9a-f]{64} .*v0\.5\.0-abcd1234\/index$/m);
    assert.match(strFromU8(entries["system/dji_glasses-maps.txt"]), /loader\.so/);
    assert.match(strFromU8(entries["system/usb.txt"]), /\/config\/usb_gadget\/g1\/UDC: f9100000\.usb/);
    assert.equal(strFromU8(entries["system/cache-recovery/last_log"]), "update ok\n");
    assert.ok(entries["system/cache-upgrade_info"]);

    const summary = JSON.parse(strFromU8(entries["summary.json"])) as DiagnosticsSummary;
    assert.equal(summary.diagnostics, 1);
    assert.equal(summary.fullBlackbox, false);
    assert.equal(summary.device.selinux, "Permissive");
    assert.equal(summary.device.platform, "zv902");
    assert.equal(summary.device.firmware, "01.00.1600");
    assert.equal(summary.tinkerglass.installed, true);
    assert.equal(summary.tinkerglass.layout, "versioned");
    assert.equal(summary.tinkerglass.version, "0.5.0");
    assert.equal(summary.tinkerglass.armed, true);
    assert.equal(summary.tinkerglass.bootTrigger, "tinkerglass");
    assert.ok(summary.otherMods.blocking.some((f) => f.mod === "helmi-mod" && f.path === "/data/helmi/current"));

    assert.equal(readFileSync(join(root, "data/tinkerglass/config/network.conf"), "utf8"), "psk=super-secret-password\n");
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

/** Where tinkerglass keeps, or once kept, a password, a key or the name of a Wi-Fi. */
const SECRET_FILES = [
  "data/tinkerglass/config/network.conf",
  "data/tinkerglass/config/network.conf.tmp.123",
  "data/tinkerglass/config/choices.json",
  "data/tinkerglass/run/network/hotspot-password",
  "data/tinkerglass/run/network/last",
  "data/tinkerglass/run/network/hostapd.conf",
  "data/tinkerglass/run/network/wpa_supplicant.conf",
  "data/tinkerglass/run/airplay/pairings.json",
  "data/tinkerglass/run/core/choices.new",
  "data/tinkerglass/data/network/hotspot-password",
  "data/tinkerglass/data/share/link",
  "data/tinkerglass/data/network/hostapd.conf",
  "data/tinkerglass/data/network/wpa_supplicant.conf",
  "data/tinkerglass/data/core/choices.json",
  "data/tinkerglass/data/core/choices.new",
  "data/tinkerglass/data/core/choices.broken",
  "data/tinkerglass/data/core/choices.broken2",
];

test("no password and no key gets into the archive, and the summary says what was left out", async () => {
  const base = tmpDir("diagnostics-secrets-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    populateRoot(root);
    const legacy = SECRET_FILES[0].replace("data/tinkerglass/", `${device.paths.legacy_data_root.slice(1)}/`);
    const all = [...SECRET_FILES, legacy];
    all.forEach((file, i) => {
      mkdirSync(dirname(join(root, file)), { recursive: true });
      writeFileSync(join(root, file), `psk=made-up-secret-${i}\n`);
    });
    writeFileSync(join(root, "data/tinkerglass/run/network/dnsmasq.conf"), "interface=wlan0\n");
    for (const fullBlackbox of [false, true]) {
      const res = await collectDiagnostics(new DiagnosticsFake(root), { client: "test", platform: "linux", fullBlackbox });
      const entries = unzipSync(res.zip!);
      for (const [name, bytes] of Object.entries(entries)) assert.ok(!strFromU8(bytes).includes("made-up-secret"), name);
      assert.ok(entries["tinkerglass/run/network/dnsmasq.conf"], "the other files of the folder stay");
      const left = res.summary.skipped.filter((s) => s.reason === "holds a password, a key or a name").map((s) => s.path);
      const looked = all.filter((f) => !f.startsWith("data/tinkerglass/data/")).map((f) => `/${f}`);
      assert.deepEqual(left.sort(), looked.sort());
    }
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

/** Made up, in the words of the kernel, wpa_supplicant and DJI's Wi-Fi service. */
const WIFI_LINES = [
  "wlan0: Trying to associate with SSID 'made-up-net'",
  "wlan0: associated with 02:00:00:00:00:01 (made-up-net)",
  "[  12.3] cfg80211_connect: made-up-net",
  "PSK=made-up-secret",
  "WifiConfig passphrase: made-up-secret",
];

test("what the logs say about the Wi-Fi does not get into the archive", async () => {
  const base = tmpDir("diagnostics-wifi-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    const files = {
      "blackbox/system/kmsg.log": ["before", ...WIFI_LINES, "auth to 02:00:00:00:00:01 (try 1)", "after"].join("\n"),
      "blackbox/system/kmsg.log.1": `${"x".repeat(200_000)} ssid=made-up-net ${"y".repeat(200_000)} made-up-net\nafter\n`,
      "blackbox/system/emmc.trace.bin": "ssid here is by chance\n",
      "blackbox/system/vmcore-1": "made-up-secret",
      "blackbox/system/coredump/core.1": "made-up-secret",
      "blackbox/wl/ap.bin": "made-up-net",
      "blackbox/wlm_persistent/net": "made-up-net",
    };
    for (const [file, text] of Object.entries(files)) {
      mkdirSync(dirname(join(root, file)), { recursive: true });
      writeFileSync(join(root, file), text);
    }
    class Logs extends DiagnosticsFake {
      override async sh(cmd: string) {
        const says = `printf '%s\\n' ok ${WIFI_LINES.map((l) => `'${l.replace(/'/g, `'\\''`)}'`).join(" ")}`;
        return super.sh(cmd.replace("dmesg 2>/dev/null", says).replace("logcat -d 2>/dev/null", says));
      }
    }
    const res = await collectDiagnostics(new Logs(root), { client: "test" });
    const entries = Object.entries(unzipSync(res.zip!)).map(([name, bytes]) => [name, strFromU8(bytes)] as const);
    for (const [name, text] of entries) assert.doesNotMatch(text, /made-up|02:00:00:00:00:01/, name);
    const has = Object.fromEntries(entries);
    assert.equal(has["blackbox/system/kmsg.log"], "before\nauth to xx:xx:xx:xx:xx:xx (try 1)\nafter");
    assert.match(has["blackbox/system/kmsg.log.1"], /^x*after\n$/);
    assert.equal(has["blackbox/system/emmc.trace.bin"], "ssid here is by chance\n");
    assert.equal(has["system/dmesg.txt"], "ok\n");
    assert.equal(has["system/logcat.txt"], "ok\n");
    const why = (path: string) => res.summary.skipped.find((s) => s.path === path)?.reason;
    assert.equal(why("/blackbox/system/kmsg.log"), "5 lines with something private left out");
    for (const path of ["/blackbox/wl", "/blackbox/wlm_persistent", "/blackbox/system/vmcore-1", "/blackbox/system/coredump/core.1"])
      assert.equal(why(path), "may hold a password or the name of a Wi-Fi", path);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("a private line is found wherever the parts of a log begin", () => {
  const log = "one\r\nthe ssid is made-up\r\n\u00e9 02-00-00-00-00-01\r\nlast";
  const bytes = new TextEncoder().encode(log);
  for (let size = 1; size <= bytes.length; size++) {
    const lines = new PrivateLines();
    let text = "";
    const decoder = new TextDecoder();
    for (let at = 0; at < bytes.length; at += size) text += decoder.decode(lines.push(bytes.subarray(at, at + size)), { stream: true });
    text += decoder.decode(lines.end());
    assert.equal(text, "one\r\n\u00e9 xx:xx:xx:xx:xx:xx\r\nlast", `${size}`);
    assert.equal(lines.dropped, 1);
  }
});

test("collectDiagnostics fullBlackbox streams entire /blackbox into sink without buffering zip", async () => {
  const base = tmpDir("diagnostics-full-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    populateRoot(root);

    const chunks: Uint8Array[] = [];
    let closed = false;
    const fake = new DiagnosticsFake(root);
    const res = await collectDiagnostics(fake, {
      client: "test 0.5.0",
      fullBlackbox: true,
      sink: {
        write: (c) => { chunks.push(c); },
        close: () => { closed = true; },
      },
    });

    assert.equal(res.zip, null);
    assert.equal(closed, true);
    const totalLen = chunks.reduce((n, c) => n + c.length, 0);
    assert.equal(res.archiveBytes, totalLen);
    assert.ok(totalLen > 0);

    const merged = new Uint8Array(totalLen);
    let off = 0;
    for (const c of chunks) { merged.set(c, off); off += c.length; }
    const entries = unzipSync(merged);
    assert.ok(entries["summary.json"]);
    assert.ok(entries["blackbox/flight0167/sdrs/S2Whole-0167-01.log"]);
    assert.ok(entries["blackbox/flight_record/DJIFlightRecord_test.txt"]);
    assert.ok(entries["blackbox/flight0166/sdrs/SDRUART-0166-01.log"]);
    const summary = JSON.parse(strFromU8(entries["summary.json"])) as DiagnosticsSummary;
    assert.equal(summary.fullBlackbox, true);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("collectDiagnostics enforces maxCompressedBytes strictly and probes boot flags independently", async () => {
  const base = tmpDir("diagnostics-budget-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    mkdirSync(join(root, "blackbox/system"), { recursive: true });
    mkdirSync(join(root, "data/tinkerglass/state"), { recursive: true });
    writeFileSync(join(root, "data/tinkerglass/state/armed"), "");
    writeFileSync(join(root, "blackbox/system/huge.gz"), new Uint8Array(64 * 1024).fill(0xab));

    const fake = new DiagnosticsFake(root);
    // Hard cap exceeded by archive output itself throws cleanly
    await assert.rejects(
      () => collectDiagnostics(fake, { client: "test 0.5.0", maxCompressedBytes: 128 }),
      /exceeded 128 byte compressed limit/,
    );

    // Budget large enough for metadata/summary, too small for huge.gz -> skips cleanly and keeps armed=true
    const res = await collectDiagnostics(fake, { client: "test 0.5.0", maxCompressedBytes: 32 * 1024, fullBlackbox: true });
    assert.ok(res.zip !== null);
    assert.ok(res.archiveBytes <= 32 * 1024);
    assert.equal(res.summary.tinkerglass.armed, true);
    assert.ok(
      res.summary.skipped.some((s) => s.path === "/blackbox/system/huge.gz" && s.reason === "archive size budget reached"),
    );
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("collectDiagnostics batches stat commands below the control-link limit", async () => {
  const base = tmpDir("diagnostics-batch-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    mkdirSync(join(root, "data/tinkerglass/log"), { recursive: true });
    for (let i = 0; i < 110; i++) {
      writeFileSync(join(root, `data/tinkerglass/log/log-${String(i).padStart(3, "0")}.txt`), `line ${i}\n`);
    }

    const statCmds: string[] = [];
    class BatchSpyFake extends DiagnosticsFake {
      override async sh(cmd: string) {
        if (cmd.startsWith("stat -c '%Y %n'")) statCmds.push(cmd);
        return super.sh(cmd);
      }
    }

    const fake = new BatchSpyFake(root);
    const res = await collectDiagnostics(fake, { client: "test 0.5.0" });
    assert.ok(statCmds.length >= 2, `expected multiple stat batches, got ${statCmds.length}`);
    for (const cmd of statCmds) {
      assert.ok(new TextEncoder().encode(cmd).length < 8191, "stat batch exceeded control-link limit");
    }
    assert.equal(
      res.summary.collected.filter((c) => c.archivePath.startsWith("tinkerglass/log/log-")).length,
      110,
    );
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("a log that fills the size budget is cut short, and the archive stays complete", async () => {
  const base = tmpDir("diagnostics-cut-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    mkdirSync(join(root, "blackbox/system"), { recursive: true });
    writeFileSync(join(root, "blackbox/system/a.log"), noise(4 * 1024 * 1024));   // hardly compresses
    writeFileSync(join(root, "blackbox/system/b.log"), "after\n");

    const max = 2 * 1024 * 1024;
    const res = await collectDiagnostics(new DiagnosticsFake(root), { client: "test 0.5.0", maxCompressedBytes: max });
    assert.ok(res.zip && res.archiveBytes <= max);
    const entries = unzipSync(res.zip);
    const cut = res.summary.collected.find((c) => c.archivePath === "blackbox/system/a.log");
    assert.equal(cut?.truncated, true);
    assert.equal(cut.totalBytes, 4 * 1024 * 1024);
    assert.equal(entries["blackbox/system/a.log"].length, cut.bytes);
    assert.ok(entries["summary.json"]);
    assert.ok(res.summary.skipped.some((s) => s.path === "/blackbox/system/b.log" && s.reason === "archive size budget reached"));
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("a read error in one file keeps the others; a failing sink ends the collection", async () => {
  const base = tmpDir("diagnostics-err-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    mkdirSync(join(root, "blackbox/system"), { recursive: true });
    writeFileSync(join(root, "blackbox/system/a.log"), "first part, lost rest\n");
    writeFileSync(join(root, "blackbox/system/b.log"), "whole\n");
    writeFileSync(join(root, "blackbox/system/c.log"), "never read\n");
    class FlakyFake extends DiagnosticsFake {
      override async pullStream(path: string, onChunk: (chunk: Uint8Array) => void | Promise<void>) {
        if (path.endsWith("/c.log")) throw new Error("no first chunk");
        await super.pullStream(path, onChunk);
        if (path.endsWith("/a.log")) throw new Error("I/O error");
      }
      override async pull(): Promise<Uint8Array> { throw new Error("read whole into memory"); }
    }
    const res = await collectDiagnostics(new FlakyFake(root), { client: "test 0.5.0" });
    const entries = unzipSync(res.zip!);
    assert.match(strFromU8(entries["blackbox/system/a.log"]), /^first part/);
    assert.equal(strFromU8(entries["blackbox/system/b.log"]), "whole\n");
    assert.equal(res.summary.collected.find((c) => c.archivePath === "blackbox/system/a.log")?.truncated, true);
    assert.ok(res.summary.skipped.some((s) => s.path === "/blackbox/system/a.log" && /I\/O error/.test(s.reason)));

    assert.ok(res.summary.skipped.some((s) => s.path === "/blackbox/system/c.log" && s.reason === "no first chunk"));

    let writes = 0;
    await assert.rejects(
      () => collectDiagnostics(new DiagnosticsFake(root), {
        client: "test 0.5.0",
        sink: { write: async () => { if (++writes > 3) throw new Error("disk full"); } },
      }),
      /disk full/,
    );
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("a path too long for one stat command does not fail the scan", async () => {
  const base = tmpDir("diagnostics-long-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    const long = Array.from({ length: 5 }, () => "'".repeat(220)).join("/");
    mkdirSync(join(root, "data/tinkerglass/log"), { recursive: true });
    writeFileSync(join(root, "data/tinkerglass/log/ok.log"), "ok\n");
    class LongFake extends DiagnosticsFake {
      override async sh(cmd: string) {
        if (Buffer.byteLength(cmd) > 8191) throw new Error("over the control link's limit");
        const r = await super.sh(cmd);
        return cmd.includes("find") && cmd.includes("data/tinkerglass/log") ? { ...r, out: `${r.out}/data/tinkerglass/log/${long}\n` } : r;
      }
    }
    const res = await collectDiagnostics(new LongFake(root), { client: "test 0.5.0" });
    assert.ok(res.summary.collected.some((c) => c.archivePath === "tinkerglass/log/ok.log"));
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("many long file names leave room for the ZIP's directory", async () => {
  const base = tmpDir("diagnostics-names-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    const dir = join(root, "blackbox/system");
    mkdirSync(dir, { recursive: true });
    for (let i = 0; i < 300; i++) writeFileSync(join(dir, `${String(i).padStart(3, "0")}-${"n".repeat(190)}`), "x");
    writeFileSync(join(dir, "z.log"), noise(512 * 1024));   // fills what is left of the budget
    class SmallChunks extends DiagnosticsFake {
      override async pullStream(path: string, onChunk: (chunk: Uint8Array) => void | Promise<void>) {
        await super.pullStream(path, async (c) => {
          for (let o = 0; o < c.length; o += 8192) await onChunk(c.subarray(o, o + 8192));
        });
      }
    }
    const max = 256 * 1024;
    const res = await collectDiagnostics(new SmallChunks(root), { client: "test 0.5.0", maxCompressedBytes: max });
    assert.ok(res.zip && res.archiveBytes <= max);
    assert.ok(unzipSync(res.zip)["summary.json"]);
    assert.equal(res.summary.collected.find((c) => c.archivePath === "blackbox/system/z.log")?.truncated, true);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("a full blackbox collects memory dumps after the logs", async () => {
  const base = tmpDir("diagnostics-full-order-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    mkdirSync(join(root, "blackbox/system/coredump"), { recursive: true });
    writeFileSync(join(root, "blackbox/system/coredump/core.bin"), randomBytes(4 * 1024 * 1024));
    writeFileSync(join(root, "blackbox/system/system.log"), "kept\n");
    const res = await collectDiagnostics(new DiagnosticsFake(root), {
      client: "test 0.5.0", fullBlackbox: true, maxCompressedBytes: 2 * 1024 * 1024,
    });
    assert.equal(strFromU8(unzipSync(res.zip!)["blackbox/system/system.log"]), "kept\n");
    assert.equal(res.summary.collected.find((c) => c.archivePath === "blackbox/system/coredump/core.bin")?.truncated, true);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

/** Made up, in the forms that were seen in logs of the goggles, and some that others use. */
const PRIVATE = {
  goggles: "9XYZT1A0042QRS",
  aircraft: "1581FMADEUP00X7K2",
  net: "Made Up Attic",
  router: "192.168.77.1",
  point: "02:0a:0b:0c:0d:0e",
  north: "12.345678",
  east: "76.543210",
};
const PRIVATE_LOG = [
  "first line",
  `DUSS5A : [ZV902] GNSS: latitude: ${PRIVATE.north}`,
  `DUSS5A : [ZV902] GNSS: longtitude: ${PRIVATE.east}`,
  `home point ${PRIVATE.north}, ${PRIVATE.east}`,
  `{"lat":${PRIVATE.north},"lng":${PRIVATE.east}}`,
  "$GNGGA,101112.00,1220.7407,N,07632.5926,E,1,12,0.5,400.0,M",
  `get sn gls sn: ${PRIVATE.goggles}`,
  `dev_role common_UAV, dev_sn ${PRIVATE.aircraft}      , host_id 0x1e00`,
  `aircraft_sn=${PRIVATE.aircraft.toLowerCase()}`,
  `now on ${PRIVATE.net}, by ${PRIVATE.router}`,
  `lease of ${PRIVATE.router}.`,
  `auth to ${PRIVATE.point}`,
  `wifimac=${PRIVATE.point.replaceAll(":", "")}`,
  "[ZV902] lat=21.5 ms, version 10.00.67.17, server 127.0.0.1",
  "last line",
].join("\n") + "\n";
const PRIVATE_WORDS = [...Object.values(PRIVATE), PRIVATE.aircraft.toLowerCase(), PRIVATE.point.replaceAll(":", ""), "1220.7407"];

/** The names of the files count too. */
function privateIn(entries: Record<string, Uint8Array>): string[] {
  return Object.entries(entries).flatMap(([name, bytes]) => {
    const text = `${name}\n${strFromU8(bytes, true)}`;
    return PRIVATE_WORDS.filter((word) => text.includes(word)).map((word) => `${name}: ${word}`);
  });
}

test("no name of a Wi-Fi, no address, no serial number and no position is in the report, wherever it was", async () => {
  const base = tmpDir("diagnostics-private-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    populateRoot(root);
    const put = (file: string, data: string | Uint8Array) => {
      mkdirSync(dirname(join(root, file)), { recursive: true });
      writeFileSync(join(root, file), data);
    };
    // every folder that the report takes something from
    const logs = [
      "data/tinkerglass/log/tinkerglass.log", "data/tinkerglass/state/last_crash", "data/tinkerglass/config/other.conf", "data/tinkerglass/run/home/home.log",
      "data/tinkerglass/run/network/dnsmasq.conf", "data/tinkerglass/run/network/dnsmasq.leases", "data/tombstones/tombstone_01", "data/anr/traces.txt", "data/helmi/log/x.log",
      "cache/recovery/last_log", "cache/upgrade_info", "vendor/build.prop", "vendor/etc/init/other.rc", "blackbox/last_drone_info", "blackbox/info/devices.json",
      "blackbox/system/system.log", "blackbox/system/kmsg.log.1", "blackbox/system/crash_log/crash2.txt", "blackbox/system/pstore/console-ramoops-0",
      "blackbox/camera/log/cam.log.1", "blackbox/codec/codec.log", "blackbox/flyctrl/fc.log", "blackbox/upgrade/up.log", "blackbox/tags/tag",
      "blackbox/flight0166/diag/diag.log", "blackbox/flight0167/dji_dsp/dsp.log", "blackbox/flight0167/sdrs/SDRUART-0167-01.log", "proc/cmdline", "proc/mounts", "proc/4242/maps",
    ];
    for (const file of logs) put(file, PRIVATE_LOG);
    put("blackbox/info/one-line.json", `{"all":"${"z ".repeat(100_000)}","sn":"${PRIVATE.aircraft}","lat":${PRIVATE.north}}`);
    put("data/tinkerglass/data/core/choices.json", `{"network":{"ssid":"${PRIVATE.net}","psk":"made-up"}}`);
    put(`blackbox/flyctrl/${PRIVATE.aircraft}.log`, "one\n");
    put(`blackbox/flyctrl/${PRIVATE.goggles}.log`, "two\n");
    const record = Buffer.concat([randomBytes(9000), Buffer.from(PRIVATE_LOG), Buffer.alloc(16)]);
    const binary = ["blackbox/flyctrl/fc.dat", "blackbox/flight0167/diag/late.dat", "data/tinkerglass/run/home/picture.raw", "blackbox/system/crash_log/crash.gz"];
    for (const file of binary) put(file, record);
    put("blackbox/flight0167/diag/late.dat", Buffer.concat([Buffer.from("a head that is a text\n".repeat(20_000)), record, randomBytes(400_000)]));

    class Goggles extends DiagnosticsFake {
      override async sh(cmd: string) {
        const says = `printf '%s\\n' ${PRIVATE_LOG.trimEnd().split("\n").map((l) => `'${l}'`).join(" ")}`;
        const r = await super.sh(cmd.replace("dmesg 2>/dev/null", says).replace("logcat -d 2>/dev/null", says));
        return { ...r, out: r.out.replaceAll("TEST_SERIAL_123", PRIVATE.goggles) };
      }
    }
    const host = ["started", `connected (USB ${PRIVATE.goggles})`];
    const res = await collectDiagnostics(new Goggles(root), { client: "test", host });
    const entries = unzipSync(res.zip!);
    assert.deepEqual(privateIn(entries), []);
    assert.doesNotMatch(JSON.stringify(res.summary), new RegExp(PRIVATE_WORDS.join("|")), "also what the page and tg show");

    // what helps to find a fault is still there
    const system = strFromU8(entries["blackbox/system/system.log"]);
    assert.match(system, /^first line$/m);
    assert.match(system, /^\[ZV902\] lat=21\.5 ms, version 10\.00\.67\.17, server 127\.0\.0\.1$/m);
    assert.match(system, /^dev_role common_UAV, dev_sn \(left out\) {6}, host_id 0x1e00$/m);
    assert.match(system, /^last line$/m);
    for (const file of ["system/logcat.txt", "system/dmesg.txt", "system/cmdline.txt", "tinkerglass/log/tinkerglass.log"]) assert.match(strFromU8(entries[file]), /last line/, file);
    // two files whose names were serial numbers
    assert.equal(Object.keys(entries).filter((k) => k.startsWith("blackbox/flyctrl/(left out)")).length, 2);
    const why = (path: string) => res.summary.skipped.filter((s) => s.path === path).map((s) => s.reason).join();
    for (const file of binary) assert.match(why(`/${file}`), /not a text/, file);
    for (const file of binary) assert.ok(!entries[file] || file.endsWith("late.dat"), file);
    assert.match(why("/blackbox/system/system.log"), /^5 lines with something private left out$/);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("names of networks, drones and phones are taken from where they are kept, and found elsewhere", async () => {
  const base = tmpDir("diagnostics-names-known-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    populateRoot(root);
    const put = (file: string, data: string) => {
      mkdirSync(dirname(join(root, file)), { recursive: true });
      writeFileSync(join(root, file), data);
    };
    const home = "data/tinkerglass/data/home";
    put(`${home}/aircraft`, "last=analog|R5|Blue Whoop\ncraft=analog|R5|Blue Whoop\ncraft=fpvos|CH 15|Merlin|3\ncraft=none||m7\npaired=1|0|madeupid9\ncraft=none||DJI\nreceiver=analog|R5|1\n");
    // copies of a damaged list (mods/home, notes.rs): drones that are in no list any more, and one is cut off
    put(`${home}/aircraft.broken`, "craft=analog|R5|Lost Heron\ncraft=analog|R5|Half Kes");
    put(`${home}/aircraft.broken12`, "\0\0\0\ncraft=fpvos|CH 15|Old Osprey\npaired=1|0|madeupid7\n");
    put(`${home}/aircraft.own.broken`, "own=1\n");
    put("data/tinkerglass/data/core/choices.json", JSON.stringify({ network: { "ssid": 'The "Attic" net', "ssid-2": "Ab", "ssid-3": "7", name: "Goggles of Ann", mode: "hotspotless" } }));
    // copies of damaged ones: networks that are in no list any more, one is cut off, and one goes on with zeros
    put("data/tinkerglass/data/core/choices.broken", '{"settings":{"network":{"ssid_1":"Lost \\"Cellar\\" net","psk_1":"x","ssid_2":"Half Gard');
    put("data/tinkerglass/data/core/choices.broken2", '{"settings":{"network":{"ssid_3":"Older Shed","ssid_4":"Zeroed\0\0\0\0');
    put("data/tinkerglass/data/core/choices.new", '{"settings":{"network":{"ssid_5":"Unfinished Barn"}}}');
    put("data/tinkerglass/data/network/wpa_supplicant.conf", 'network={\n ssid="quo"ted"\n}\nnetwork={\n ssid=5ac3bc726963686e6574\n}\n');
    put("data/tinkerglass/data/network/last", "Only Here\n");
    put("data/tinkerglass/run/network/dnsmasq.leases", "1798500000 02:0a:0b:0c:0d:0e 192.168.77.5 Anns-Pocket 01:02\n1798500000 02:0a:0b:0c:0d:0f 192.168.77.6 * *\n");
    const page = "title=Blue Whoop\n";
    put("data/tinkerglass/run/home/here", page);
    const names = ["Blue Whoop", "Lost Heron", "Half Kes", "Old Osprey", "madeupid7", "Merlin|3", "m7", "madeupid9", 'The "Attic" net', 'The \\"Attic\\" net', "Ab", "Goggles of Ann", 'quo"ted', "Z\u00fcrichnet", "Z\\xc3\\xbcrichnet", "Only Here", "Anns-Pocket", 'Lost "Cellar" net', "Half Gard", "Older Shed", "Zeroed", "Unfinished Barn"];
    put("data/tinkerglass/log/tinkerglass.log", names.map((n) => `on <${n}> now\n`).join("") + "DJI and analog, slot 7, abc, Abs\n");
    const res = await collectDiagnostics(new DiagnosticsFake(root), { client: "test" });
    const entries = unzipSync(res.zip!);
    assert.equal(strFromU8(entries["tinkerglass/log/tinkerglass.log"]), "on <(left out)> now\n".repeat(names.length) + "DJI and analog, slot 7, abc, Abs\n");
    assert.ok(!Object.keys(entries).some((k) => k.endsWith("home/here")));
    assert.ok(res.summary.skipped.some((s) => s.path.endsWith("/run/home/here") && s.reason === "holds a password, a key or a name"));
    for (const [file, bytes] of Object.entries(entries)) for (const n of ["Whoop", "Heron", "Half Kes", "Osprey", "madeupid7", "Attic", "Cellar", "Half Gard", "Older Shed", "Zeroed", "Barn", "Only Here", "Pocket", "madeupid9"]) assert.ok(!strFromU8(bytes, true).includes(n), `${file}: ${n}`);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("no diagnostics without the names: each of them is read before the logs, and an error ends it", async () => {
  const base = tmpDir("diagnostics-names-first-");
  try {
    const root = mkdtempSync(join(base, "g-"));
    populateRoot(root);
    const last = join(root, "data/tinkerglass/data/network/last");
    const chunks: Uint8Array[] = [];
    const sink = { write: async (c: Uint8Array) => { chunks.push(c); }, close: async () => {} };
    const make = (dev: DiagnosticsFake) => collectDiagnostics(dev, { client: "test", sink });
    // there, and not readable: a folder in its place
    mkdirSync(last, { recursive: true });
    await assert.rejects(make(new DiagnosticsFake(root)), /^Error: no report made, .*\/network\/last not readable: code 1$/);
    rmSync(last, { recursive: true });

    // the link breaks at each of the first requests; asked for logs only after all of them
    const seen: string[] = [];
    let breaksAt = Infinity;
    class Breaks extends DiagnosticsFake {
      override async sh(cmd: string) {
        if (seen.length === breaksAt) throw new Error("link lost");
        seen.push(cmd);
        return super.sh(cmd);
      }
    }
    await make(new Breaks(root));
    const logsAt = seen.findIndex((c) => c.includes("dmesg"));
    assert.ok(logsAt > 5 && seen.slice(0, logsAt).every((c) => c.startsWith("getprop") || c.startsWith("if [ -d /data/tinkerglass/data/home ]") || c.includes("dd if=")));
    chunks.length = 0;
    for (breaksAt = 0; breaksAt < logsAt; breaksAt++) {
      seen.length = 0;
      await assert.rejects(make(new Breaks(root)), /^Error: no report made, .* not readable: link lost$/);
    }
    assert.equal(chunks.length, 0);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("a crash report keeps its stack, not its memory", () => {
  const report = ["pid: 1, tid: 2, name: x", "    x0  0000000000000000  x1  0000007fdb8c3a10  x2  0000000000000001", "    #00 pc 000000000001f0ac  /system/lib64/libc.so (abort+116)", "memory near x1:"];
  const rows = ["    0000007fdb8c3a10 4d61646520557020 417474696300000a  Made Up Attic...", "    ffd01230 4d616465 20557020 41747469 63000000  Made Up Attic..."];
  assert.deepEqual(withoutPrivateLines([...report, ...rows, "end"].join("\n")), { text: [...report, "end"].join("\n"), dropped: 2 });
});

test("a text is known by its first part", () => {
  const bytes = (s: string) => new TextEncoder().encode(s);
  for (const text of ["", "a\tb\r\n", "\u001b[31mred\u001b[0m", "\u4e2d\u6587\u65e5\u5fd7", `${"\0".repeat(5000)}after a power cut`]) assert.ok(looksLikeText(bytes(text)), JSON.stringify(text.slice(0, 20)));
  assert.ok(!looksLikeText(randomBytes(4096)));
  assert.ok(!looksLikeText(new Uint8Array(new Float64Array([12.345678, 76.54321, 1, 2, 3, 4]).buffer)));
});
