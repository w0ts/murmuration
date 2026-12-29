"""A made-up card: recordings with a real index, and a hole where the pictures would be. card.py <DCIM folder> [odd]
SPDX-License-Identifier: AGPL-3.0-or-later"""
import os
import struct
import sys
import time

RATE, SCALE, BYTES_A_SECOND = 60, 60000, 5_000_000
LENGTHS = (52, 187, 34, 241, 396, 128, 520)     # seconds, the oldest first
START = time.mktime((2026, 12, 20, 11, 32, 0, 0, 0, -1))


def box(kind, *inside):
    data = b"".join(inside)
    return struct.pack(">I4s", 8 + len(data), kind) + data


def index(seconds, width, height, codec):
    frames, ticks = seconds * RATE, seconds * SCALE
    entry = box(codec, bytes(6), struct.pack(">H", 1), bytes(16), struct.pack(">HH", width, height), bytes(50))
    table = box(b"stbl", box(b"stsd", bytes(4), struct.pack(">I", 1), entry), box(b"stts", bytes(4), struct.pack(">III", 1, frames, SCALE // RATE)),
                box(b"stsz", bytes(4), struct.pack(">II", 100, frames)))
    media = box(b"mdia", box(b"mdhd", bytes(12), struct.pack(">II", SCALE, ticks), bytes(4)), box(b"hdlr", bytes(8), b"vide", bytes(13)), box(b"minf", table))
    return box(b"moov", box(b"mvhd", bytes(12), struct.pack(">II", SCALE, ticks), bytes(80)), box(b"trak", media))


def recording(folder, name, day, seconds, width=1920, height=1080, codec=b"avc1", whole=True):
    path, size = os.path.join(folder, name), seconds * BYTES_A_SECOND
    with open(path, "wb") as f:
        f.write(box(b"ftyp", b"qt  ", bytes(4)))
        f.write(struct.pack(">I4sQ", 1, b"mdat", 16 + size))
        f.truncate(f.tell() + size)
        f.seek(0, os.SEEK_END)
        if whole:
            f.write(index(seconds, width, height, codec))
    when = START + day * 93_600
    os.utime(path, (when, when))


def lossless(folder, name, day, first, frames, start_us):
    """A piece of an HDZero recording: every picture has its head, the last word and nothing between"""
    path, size = os.path.join(folder, name), 172_032
    with open(path, "wb") as f:
        for i in range(frames):
            seq, us = first + i, start_us + i * 16_667
            head = struct.pack("<IHHIIQQIHH", 0x4C43464F, 1, 1, size, seq, us, 0, 1200, 960, 720)
            f.seek(i * size)
            f.write(head.ljust(120, bytes(1)) + struct.pack("<I", 16_666_667))
            f.seek((i + 1) * size - 4)
            f.write(struct.pack("<I", 0x4C43464F ^ seq))
    when = START + day * 93_600
    os.utime(path, (when, when))


def main():
    folder = os.path.join(sys.argv[1], "100MEDIA")
    os.makedirs(folder, exist_ok=True)
    for i, seconds in enumerate(LENGTHS):
        recording(folder, f"DJI_010{i + 1}.MOV", i, seconds)
    beside = os.path.join(os.path.dirname(os.path.abspath(sys.argv[1])), "OpenOFDM")
    os.makedirs(beside, exist_ok=True)
    lossless(beside, "OFDM_0001.cells", -5, 0, 1200, 7_000_000)
    for part, name in enumerate(("OFDM_0002.cells", "OFDM_0002_2.cells", "OFDM_0002_3.cells")):      # one recording in three files
        lossless(beside, name, -4, part * 600, 600, 9_000_000 + part * 600 * 16_667)
    if "odd" in sys.argv[2:]:
        recording(folder, "DJI_0098.MP4", -2, 95, 3840, 2160, b"hvc1")
        recording(folder, "DJI_0099.MOV", -1, 71, whole=False)


main()
