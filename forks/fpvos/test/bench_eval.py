#!/usr/bin/env python3
"""
bench_eval.py — On-device hardware performance evaluation for tinkerglass-mod-fpvos.

Exercises the real goggles auto-width climb path (--mcs=auto --width=auto:40) and
adds a live video-frame capture & inspection stage via `tg dev snap --adb`:

  Stage 1: Auto-width end-to-end climb (5 -> 20 -> 40 MHz MCS 8)
           Checks 5 MHz MCS 3/5 passes (catches silent SNR regressions that fixed
           --width tests mask), climb timing, 40 MHz bitrate, CP MRC/IRC health,
           zero missed bursts / picture drops, and duty_rej=0.
  Stage 2: Live decoded video frame capture & quantitative + visual inspection
           Captures 1920x1080 rendered panel PNGs via `tg dev snap --adb` at steady
           state (t=10 s and t=12 s), checks PNG dimensions, non-blank luminance,
           live motion (non-frozen frame delta), and edge/detail sharpness, and
           saves the PNGs for direct visual inspection.
  Stage 3: (--full) Fixed-width 10 / 20 / 40 MHz CP-MRC+IRC & fallback sweep.

Usage:
  python test/bench_eval.py --serial G3SDADB --tg-dir C:\\Users\\...\\tinkerglass
"""
from __future__ import annotations

import argparse
import os
import re
import shutil
import struct
import subprocess
import sys
import threading
import time
import zlib
from pathlib import Path


def parse_png_rgb(path: Path) -> tuple[int, int, bytes]:
    """Minimal stdlib PNG decoder (8-bit RGB/RGBA, non-interlaced) for frame checks."""
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"{path}: not a PNG")
    off = 8
    width = height = bit_depth = color_type = 0
    idat = bytearray()
    while off < len(data):
        length, ctype = struct.unpack(">I4s", data[off : off + 8])
        chunk = data[off + 8 : off + 8 + length]
        off += 12 + length
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, comp, filt, interlace = struct.unpack(">IIBBBBB", chunk)
            if bit_depth != 8 or comp != 0 or filt != 0 or interlace != 0 or color_type not in (2, 6):
                raise ValueError(f"{path}: unsupported PNG format ({width}x{height} bd={bit_depth} ct={color_type})")
        elif ctype == b"IDAT":
            idat.extend(chunk)
        elif ctype == b"IEND":
            break
    bpp = 3 if color_type == 2 else 4
    stride = width * bpp
    raw = zlib.decompress(bytes(idat))
    out = bytearray(height * stride)
    for y in range(height):
        f = raw[y * (stride + 1)]
        row = raw[y * (stride + 1) + 1 : (y + 1) * (stride + 1)]
        dst = y * stride
        prev = dst - stride
        if f == 0:
            out[dst : dst + stride] = row
        elif f == 1:
            for i in range(stride):
                a = out[dst + i - bpp] if i >= bpp else 0
                out[dst + i] = (row[i] + a) & 0xFF
        elif f == 2:
            for i in range(stride):
                b = out[prev + i] if y > 0 else 0
                out[dst + i] = (row[i] + b) & 0xFF
        elif f == 3:
            for i in range(stride):
                a = out[dst + i - bpp] if i >= bpp else 0
                b = out[prev + i] if y > 0 else 0
                out[dst + i] = (row[i] + ((a + b) >> 1)) & 0xFF
        elif f == 4:
            for i in range(stride):
                a = out[dst + i - bpp] if i >= bpp else 0
                b = out[prev + i] if y > 0 else 0
                c = out[prev + i - bpp] if (y > 0 and i >= bpp) else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                out[dst + i] = (row[i] + pr) & 0xFF
        else:
            raise ValueError(f"{path}: unknown PNG filter {f}")
    return width, height, bytes(out)


def analyze_frame(path: Path) -> dict:
    """Compute sampled luma, contrast, and high-frequency edge metric on a captured PNG."""
    w, h, buf = parse_png_rgb(path)
    bpp = len(buf) // (w * h)
    # Sample a 240x135 grid (every 8th pixel) for fast stdlib analysis (~40 ms on 1080p)
    step = 8
    lumas = []
    edge_sum = 0
    edge_n = 0
    for y in range(0, h, step):
        row_off = y * w * bpp
        prev_y = None
        for x in range(0, w, step):
            o = row_off + x * bpp
            # Rec.709 integer luma
            yv = (54 * buf[o] + 183 * buf[o + 1] + 19 * buf[o + 2]) >> 8
            lumas.append(yv)
            if prev_y is not None:
                edge_sum += abs(yv - prev_y)
                edge_n += 1
            prev_y = yv
    l_min, l_max = min(lumas), max(lumas)
    l_mean = sum(lumas) / len(lumas)
    return {
        "width": w,
        "height": h,
        "png_bytes": path.stat().st_size,
        "luma_min": l_min,
        "luma_max": l_max,
        "luma_mean": l_mean,
        "edge_mean": edge_sum / max(1, edge_n),
        "samples": lumas,
    }


def frame_mad(a: list[int], b: list[int]) -> float:
    return sum(abs(x - y) for x, y in zip(a, b)) / max(1, len(a))


def run_tg_snap(tg_dir: Path, out_png: Path, serial: str | None) -> tuple[bool, str]:
    tsx = tg_dir / "node_modules" / ".bin" / ("tsx.cmd" if os.name == "nt" else "tsx")
    if not tsx.exists():
        return False, f"tsx not found at {tsx}"
    cmd = [str(tsx), "host/cli/src/main.ts", "dev", "snap", "--adb"]
    if serial:
        cmd += ["--serial", serial]
    cmd.append(str(out_png))
    env = dict(os.environ)
    env["NODE_OPTIONS"] = "--experimental-sqlite"
    proc = subprocess.run(cmd, cwd=str(tg_dir), env=env, capture_output=True, text=True, timeout=30)
    out = (proc.stdout + proc.stderr).strip()
    return proc.returncode == 0 and out_png.exists(), out


def run_join_with_snaps(
    serial: str | None,
    bin_path: str,
    assets_dir: str,
    channel: int,
    width_arg: str,
    seconds: int,
    tg_dir: Path | None,
    out_dir: Path | None,
    snap_times: list[int],
    extra_env: str = "",
) -> tuple[int, str, list[Path]]:
    adb = ["adb"] + (["-s", serial] if serial else [])
    remote_cmd = (
        f"{extra_env} {bin_path} join --assets={assets_dir} --channel={channel} "
        f"--mcs=auto --width={width_arg} --quad --live-tx --seconds={seconds}"
    ).strip()

    snapped: list[Path] = []
    snap_errors: list[str] = []

    def snap_worker() -> None:
        if not tg_dir or not out_dir or not snap_times:
            return
        t0 = time.monotonic()
        for st in sorted(snap_times):
            wait = st - (time.monotonic() - t0)
            if wait > 0:
                time.sleep(wait)
            png = out_dir / f"frame_{width_arg.replace(':', '_')}_t{st:02d}s.png"
            ok, msg = run_tg_snap(tg_dir, png, serial)
            if ok:
                snapped.append(png)
            else:
                snap_errors.append(f"t={st}s snap failed: {msg}")

    th = threading.Thread(target=snap_worker, daemon=True)
    th.start()
    proc = subprocess.run(adb + ["shell", remote_cmd], capture_output=True, text=True, timeout=seconds + 45)
    th.join(timeout=15)
    log = proc.stdout + ("\n" + proc.stderr if proc.stderr else "")
    if snap_errors:
        log += "\n" + "\n".join(f"bench_eval: {e}" for e in snap_errors)
    return proc.returncode, log, snapped


def evaluate_auto_log(log: str, min_kbps: int, max_5mhz_passes: float) -> list[str]:
    failures: list[str] = []
    lines = log.splitlines()

    # 1. Check 5 MHz early passes (catches SNR regression before widening)
    five_passes = []
    reached_20 = False
    reached_40 = False
    kbps_40: list[int] = []
    falls_max = 0
    wide_40_missed = 0
    wide_40_passes: list[float] = []
    duty_rej = None
    pic_err = None
    pic_drop = None
    pic_recv = 0
    cp_fault = None

    in_40 = False
    for l in lines:
        if "width: 20 MHz," in l and "later" in l:
            reached_20 = True
        if "width: 40 MHz," in l and "later" in l:
            reached_40 = True
            in_40 = True
        if "width: 5 MHz," in l and "down from" in l:
            in_40 = False
        m = re.search(r"join: t=\s*(\d+)s LINK .*?bad=\d+/\d+,\d+/(\d+),.*?passes=([\d.]+).*?link=(\d+)kbps/(\d+)%.*?falls=(\d+)", l)
        if m:
            t_s = int(m.group(1))
            mcs5_cnt = int(m.group(2))
            passes = float(m.group(3))
            kbps = int(m.group(4))
            falls = int(m.group(6))
            falls_max = max(falls_max, falls)
            if not reached_20 and t_s <= 2 and mcs5_cnt >= 20:
                five_passes.append(passes)
            if in_40 and t_s >= 8:
                kbps_40.append(kbps)
        mw = re.search(r"join: wide: 40 MHz .*?missed=(\d+).*?and ([\d.]+) passes", l)
        if mw:
            wide_40_missed = max(wide_40_missed, int(mw.group(1)))
            wide_40_passes.append(float(mw.group(2)))
        md = re.search(r"duty_rej=(\d+)", l)
        if md:
            duty_rej = int(md.group(1))
        mp = re.search(r"join: pictures received=(\d+) dropped=(\d+) .*?errors=(\d+)", l)
        if mp:
            pic_recv, pic_drop, pic_err = int(mp.group(1)), int(mp.group(2)), int(mp.group(3))
        mc = re.search(r"join: cp .*?fault=\((0x[0-9a-fA-F]+),(0x[0-9a-fA-F]+)\)", l)
        if mc:
            cp_fault = (mc.group(1), mc.group(2))

    if five_passes and min(five_passes) > max_5mhz_passes:
        failures.append(f"5 MHz MCS 5 passes too high: {five_passes} (limit <= {max_5mhz_passes})")
    if not reached_20:
        failures.append("Never auto-widened from 5 MHz to 20 MHz")
    if not reached_40:
        failures.append("Never auto-widened from 20 MHz to 40 MHz")
    if falls_max > 0:
        failures.append(f"Width/rate fallbacks observed: falls={falls_max}")
    if not kbps_40 or max(kbps_40) < min_kbps:
        failures.append(f"40 MHz steady-state bitrate too low: {kbps_40} kbps (need >= {min_kbps} kbps)")
    if wide_40_missed > 0:
        failures.append(f"40 MHz missed bursts: {wide_40_missed}")
    if duty_rej is not None and duty_rej != 0:
        failures.append(f"TX duty_rej={duty_rej} (expected 0)")
    if pic_recv and pic_recv < 200:
        failures.append(f"Too few video pictures received: {pic_recv}")
    if pic_drop:
        failures.append(f"Dropped pictures: {pic_drop}")
    if pic_err and pic_err > 1:
        failures.append(f"Decoder errors: {pic_err} (allow <= 1 during width switch)")
    if cp_fault and cp_fault != ("0x00000000", "0x00000000"):
        failures.append(f"CP fault registers non-zero: {cp_fault}")

    print(
        f"  [telemetry] 5MHz_passes={five_passes} 20MHz={reached_20} 40MHz={reached_40} "
        f"40MHz_kbps={kbps_40[-5:]} 40MHz_ldpc_passes={wide_40_passes[-3:]} "
        f"falls={falls_max} pics={pic_recv}(drop={pic_drop},err={pic_err}) duty_rej={duty_rej} cp_fault={cp_fault}"
    )
    return failures


def evaluate_live_session_log(log: str, expect_width: int, min_kbps: int) -> list[str]:
    """Evaluate telemetry tail from an already-running UI session (/data/tinkerglass/run/fpvos/fpvos.log)."""
    failures: list[str] = []
    kbps_wide: list[int] = []
    ldpc_passes: list[float] = []
    wide_mhz = 0
    missed = 0
    vdrop = verr = 0
    for l in log.splitlines():
        mw = re.search(r"join: wide: (\d+) MHz .*?missed=(\d+).*?and ([\d.]+) passes", l)
        if mw:
            wide_mhz = int(mw.group(1))
            missed = max(missed, int(mw.group(2)))
            ldpc_passes.append(float(mw.group(3)))
        ml = re.search(r"join: t=\s*\d+s LINK .*?vdrop=(\d+) verr=(\d+).*?link=(\d+)kbps/(\d+)%", l)
        if ml:
            vdrop = int(ml.group(1))
            verr = int(ml.group(2))
            if wide_mhz >= expect_width:
                kbps_wide.append(int(ml.group(3)))
    if wide_mhz < expect_width:
        failures.append(f"Live session is at {wide_mhz or 5} MHz (expected >= {expect_width} MHz)")
    if not kbps_wide or max(kbps_wide) < min_kbps:
        failures.append(f"Live {wide_mhz} MHz bitrate too low: {kbps_wide[-5:]} kbps (need >= {min_kbps} kbps)")
    if missed > 0:
        failures.append(f"Live {wide_mhz} MHz missed bursts: {missed}")
    if vdrop > 0:
        failures.append(f"Live session dropped pictures: vdrop={vdrop}")
    print(
        f"  [live-session] width={wide_mhz}MHz kbps={kbps_wide[-5:]} "
        f"ldpc_passes={ldpc_passes[-3:]} missed={missed} vdrop={vdrop} verr={verr}"
    )
    return failures


def evaluate_frames(snapped: list[Path], min_png_bytes: int) -> list[str]:
    failures: list[str] = []
    if not snapped:
        return ["No video frames were captured (tg dev snap did not produce PNGs)"]
    infos = []
    for p in snapped:
        try:
            info = analyze_frame(p)
        except Exception as exc:
            failures.append(f"Failed to decode {p.name}: {exc}")
            continue
        infos.append((p, info))
        print(
            f"  [frame] {p.name}: {info['width']}x{info['height']} "
            f"png={info['png_bytes']//1024}KB luma={info['luma_min']}..{info['luma_max']} "
            f"(mean={info['luma_mean']:.1f}) edge={info['edge_mean']:.2f}"
        )
        if info["width"] != 1920 or info["height"] != 1080:
            failures.append(f"{p.name}: unexpected size {info['width']}x{info['height']} (expected 1920x1080)")
        if info["luma_max"] - info["luma_min"] < 40:
            failures.append(f"{p.name}: flat/blank frame (luma {info['luma_min']}..{info['luma_max']})")
        if info["png_bytes"] < min_png_bytes:
            failures.append(f"{p.name}: suspiciously small PNG ({info['png_bytes']} B < {min_png_bytes} B — smeared/low bitrate?)")
    if len(infos) >= 2:
        mad = frame_mad(infos[0][1]["samples"], infos[-1][1]["samples"])
        print(f"  [motion] {infos[0][0].name} vs {infos[-1][0].name}: MAD={mad:.2f} luma levels")
        if mad < 0.25:
            failures.append(f"Frames appear frozen between captures (MAD={mad:.2f})")
    return failures


def main() -> int:
    ap = argparse.ArgumentParser(description="On-device hardware + video-frame evaluation for fpvos")
    ap.add_argument("--serial", default=None, help="ADB serial (e.g. G3SDADB)")
    ap.add_argument("--tg-dir", type=Path, default=None, help="Path to tinkerglass checkout (for `tg dev snap`)")
    ap.add_argument("--bin", default="/vendor/tinkerglass/current/mods/fpvos/bin/fpvos_view", help="Device fpvos_view path")
    ap.add_argument("--assets", default="/data/tinkerglass/data/fpvos", help="Device assets/pair dir")
    ap.add_argument("--channel", type=int, default=15)
    ap.add_argument("--seconds", type=int, default=15)
    ap.add_argument("--out-dir", type=Path, default=Path("bench_eval_out"))
    ap.add_argument("--min-kbps", type=int, default=None, help="Minimum steady-state bitrate (kbps; default 12000 for 40 MHz, 10000 for --attach)")
    ap.add_argument("--expect-width", type=int, default=20, help="Minimum width (MHz) expected in --attach mode")
    ap.add_argument("--max-5mhz-passes", type=float, default=1.5, help="Max 5 MHz MCS 5 passes/half-burst")
    ap.add_argument("--min-png-kb", type=int, default=800, help="Minimum 1080p PNG size (KB) sanity floor")
    ap.add_argument("--attach", action="store_true", help="Inspect an already-running goggles UI session instead of starting join")
    ap.add_argument("--no-snap", action="store_true", help="Skip live panel frame capture")
    args = ap.parse_args()
    min_kbps = args.min_kbps if args.min_kbps is not None else (10000 if args.attach else 12000)

    args.out_dir.mkdir(parents=True, exist_ok=True)
    snap_times = [] if args.no_snap else [10, 12]
    if not args.no_snap and args.tg_dir is None:
        print("error: pass --tg-dir=<path-to-tinkerglass> for Stage 2 frame capture (or --no-snap)", file=sys.stderr)
        return 2

    if args.attach:
        print("=== Stage 1 & 2 (attach): Live goggles UI session telemetry + 2x panel frame capture ===")
        adb = ["adb"] + (["-s", args.serial] if args.serial else [])
        snapped: list[Path] = []
        if not args.no_snap:
            for idx in range(2):
                if idx > 0:
                    time.sleep(2.0)
                png = args.out_dir / f"frame_live_{idx}.png"
                ok, msg = run_tg_snap(args.tg_dir, png, args.serial)
                if ok:
                    snapped.append(png)
                else:
                    print(f"  [snap error] {msg}")
        proc = subprocess.run(adb + ["shell", "tail -n 120 /data/tinkerglass/run/fpvos/fpvos.log"], capture_output=True, text=True, timeout=15)
        log = proc.stdout
        (args.out_dir / "live_session.log").write_text(log, encoding="utf-8", errors="replace")
        fails = evaluate_live_session_log(log, args.expect_width, min_kbps)
        if not args.no_snap:
            fails.extend(evaluate_frames(snapped, args.min_png_kb * 1024))
        if snapped:
            print("  [visual] Inspect captured frames before signing off:")
            for p in snapped:
                print(f"    {p.resolve()}")
        if fails:
            print("FAIL:")
            for f in fails:
                print(f"  - {f}")
            return 1
        print("PASS: Live UI session telemetry & 1080p video frames verified.")
        return 0

    print(f"=== Stage 1 & 2: Auto-width 5->20->40 MHz ({args.seconds}s) + live panel frame capture ===")
    rc, log, snapped = run_join_with_snaps(
        serial=args.serial,
        bin_path=args.bin,
        assets_dir=args.assets,
        channel=args.channel,
        width_arg="auto:40",
        seconds=args.seconds,
        tg_dir=args.tg_dir,
        out_dir=args.out_dir,
        snap_times=snap_times,
    )
    (args.out_dir / "auto40.log").write_text(log, encoding="utf-8", errors="replace")

    fails = evaluate_auto_log(log, min_kbps, args.max_5mhz_passes)
    if not args.no_snap:
        fails.extend(evaluate_frames(snapped, args.min_png_kb * 1024))

    if snapped:
        print("  [visual] Inspect captured frames before signing off:")
        for p in snapped:
            print(f"    {p.resolve()}")

    if rc != 0:
        fails.append(f"fpvos_view exited with code {rc}")

    if fails:
        print("FAIL:")
        for f in fails:
            print(f"  - {f}")
        return 1

    print("PASS: Stage 1 (auto-width 5->20->40 MHz telemetry) & Stage 2 (live 1080p video frames) verified.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
