"""Checks the answers. Run from this repository: python3 test/responder_test.py"""

import struct
import subprocess
import tempfile
import xml.etree.ElementTree as xml

# Board, release and module version. The first two are the Goggles N3 and Goggles 3.
N3 = ("zv300 gl Ver.02", "01.00.0900", "10.00.59.41")
G3 = ("zv902 gl Ver.04", "01.00.1700", "10.00.69.07")
PHONE, PC, UPDATER = 0x0200, 0x0A01, 0x1C05
HEADER = struct.Struct("<IHHHHHHIHH")

# What dji_sys (0x1c01) of a Goggles N3 on 01.00.1500 answered to a version request from 0x1e07.
REAL = bytes.fromhex(
    "2112adde0000071e011c00002143c000010000001f000000"
    "00127a7633303020676c205665722e3032000745000a0745000a010000c000"
)
# What the updater of a Goggles 3 on 01.00.1600 answered.
REAL_G3 = bytes.fromhex("00127a76393032 20676c205665722e3034 00 1143000a 1143000a 010000c0 00")


def parse_version(data):
    board = data[2:18].rstrip(b"\0").decode()
    return board, *("%02d.%02d.%02d.%02d" % tuple(data[at:at + 4][::-1]) for at in (18, 22))


def parse_package(data):
    return "%02d.%02d.%02d%02d" % tuple(data[9:13][::-1])


def read_file(program, goggles, kind=1, length=256):
    """Asks for a file in parts."""
    content, left = b"", 1
    while left:
        wanted = request(0x4F, struct.pack("<BII", kind, len(content), length))
        data = reply(ask(program, wanted, goggles=goggles)[0], 0x4F)
        result, size, left = struct.unpack_from("<BII", data)
        assert result == 0 and 0 < size == len(data) - 9 <= 256
        content += data[9:]
    return content


def read_config(program, goggles, length=256):
    """Finds the XML in the config the way DJI Fly does."""
    config = read_file(program, goggles, 1, length)
    header, signature = struct.unpack_from("<II", config, 0x10)
    parts, = struct.unpack_from("<I", config, 0x9C)
    offset, size = struct.unpack_from("<II", config, 0xC4)
    assert config[:4] == b"IM*H" and parts == 1 and header + signature + offset + size == len(config)
    return config, xml.fromstring(config[-size:])


def ask(program, *messages, goggles=N3):
    text = "".join(message.hex() + "\n" for message in messages)
    lines = subprocess.run([program, *goggles], input=text, capture_output=True, text=True, check=True).stdout.splitlines()
    return [(int(size), bytes.fromhex(data)) for size, _, data in (line.partition(" ") for line in lines)]


def request(command, payload=b"", sender=PHONE, receiver=UPDATER, attributes=0x40):
    return HEADER.pack(0xDEAD1221, 0, receiver, sender, 0, 0x4321, attributes, command, len(payload), 0) + payload


def reply(result, command, receiver=PHONE):
    size, data = result
    assert size == len(data)
    assert HEADER.unpack(data[:24]) == (0xDEAD1221, 0, receiver, UPDATER, 0, 0x4321, 0xC0, command, size - 24, 0)
    return data[24:]


def check_registration(goggles, receiver, flags, *files, command=0x82):
    size, data = ask(program, goggles=(*goggles, f"{receiver:x}", *files))[0]
    assert HEADER.unpack(data[:24]) == (0xDEAD1221, 0, receiver, UPDATER, 0, 0x4321, 0x40, command, 64, 0)
    product, *fields = struct.unpack("<32sIIIB19s", data[24:])
    assert size == 88 and product.rstrip(b"\0").decode() == goggles[0][:5].upper()
    assert fields == [UPDATER, 0, UPDATER, flags, bytes(19)]


# Shaped like DJI's files on the goggles.
CONFIG = b"IM*H" + bytes(0x25C) + b"""<?xml version="1.0" encoding="utf-8"?>
<dji><device id="zv300"><firmware formal="01.00.1500"><release version="01.00.1500" antirollback="0">
<module id="2805" version="10.00.69.07" size="1">zv300_2805_v10.00.69.07_20261217.ar0.pro.fw.sig</module>
<module id="1403" version="48.00.07.47" size="1">zv300_1403_v48.00.07.47_20260113.pro.fw.sig</module>
</release></firmware></device></dji>
"""
INFO = b"""{"device_list": [{"device_name": "ZV300", "version": "01.00.15.00", "module_list": [
{"module_name": "ZV300_E3T", "version": "10.00.69.07", "loader": "10.00.69.07"},
{"module_name": "ZV300_GFSK", "version": "-"}], "backup_package_list": [
{"package_name": "zv300_2805_v10.00.69.07_20261217.ar0.pro.fw.sig"}]}]}"""

with tempfile.TemporaryDirectory() as folder:
    program = folder + "/responder"
    subprocess.run(["cc", "-Wall", "-Wextra", "-fsanitize=address,undefined", "-Isrc", "test/responder_test.c",
                    "-o", program], check=True)

    # The same as the real ones but for the address and the version.
    ours = ask(program, request(0x01, sender=0x1E07))[0][1]
    assert ours[:8] + REAL[8:10] + ours[10:42] + REAL[42:50] + ours[50:] == REAL
    ours = reply(ask(program, request(0x01), goggles=G3)[0], 0x01)
    assert ours[:18] + REAL_G3[18:26] + ours[26:len(REAL_G3)] == REAL_G3

    others = (N3[0], "01.00.1500", "10.00.69.07"), (G3[0], "01.00.1600", "10.00.67.17")
    for goggles in (N3, G3, *others):
        board, release, module = goggles
        messages = request(0x01), request(0x4F, b"\4" + bytes(8)), request(0x4F, b"\4" + bytes(8), PC)
        answers = ask(program, *messages, goggles=goggles)
        assert parse_version(reply(answers[0], 0x01)) == (board, module, module)
        assert parse_package(reply(answers[1], 0x4F)) == release
        assert parse_package(reply(answers[2], 0x4F, PC)) == release

        config, root = read_config(program, goggles)
        assert root.find("device").get("id") == board[:5]
        assert root.find("device/firmware/release").get("version") == release
        assert read_config(program, goggles, 100)[0] == read_config(program, goggles, 4096)[0] == config
        for offset in len(config), len(config) + 1, 0xFFFFFFFF:
            past = request(0x4F, b"\1" + struct.pack("<II", offset, 256))
            assert reply(ask(program, past, goggles=goggles)[0], 0x4F) == bytes(9)

        for receiver in PHONE, PC:
            check_registration(goggles, receiver, 4 if goggles[0] == N3[0] else 0)

        # With DJI's files of the installed 01.00.1500: all versions in them are the reported ones.
        files = folder + "/config", folder + "/info"
        for path, content in zip(files, (CONFIG, INFO)):
            with open(path, "wb") as f:
                f.write(content)
        with_files = *goggles, "0", *files
        dotted = f"{release[:8]}.{release[8:]}"
        expected = CONFIG.replace(b"01.00.1500", release.encode()).replace(b"10.00.69.07", module.encode())
        assert read_file(program, with_files) == expected
        expected = INFO.replace(b"01.00.15.00", dotted.encode()).replace(b"10.00.69.07", module.encode())
        assert read_file(program, with_files, 5) == expected
        check_registration(goggles, PC, 6 if goggles[0] == N3[0] else 2, *files)
        for receiver in PHONE, PC:
            check_registration(goggles, receiver, 0, *files, "", "device", command=0x81)

        # The mod's own config is only used for its own release.
        own = folder + "/own"
        added = CONFIG.replace(b"01.00.1500", b"01.00.0900") + b"signature"
        with open(own, "wb") as f:
            f.write(added)
        assert (read_file(program, (*with_files, own)) == added) == (release == "01.00.0900")

        # A config without versions is not used, and the module list then neither.
        with open(files[0], "wb") as f:
            f.write(b"IM*H" + bytes(600))
        assert read_file(program, with_files) == config
        assert reply(ask(program, request(0x4F, b"\5" + bytes(8)), goggles=with_files)[0], 0x4F) == b"\xe0"

    # Everything that starts or feeds an update is refused, and so are the other files.
    for command in (0x07, 0x08, 0x09, 0x0A, 0x0B, 0x2A, 0x41, 0x42, 0x83, 0x84, 0x85):
        assert reply(ask(program, request(command, b"\4" + bytes(15)))[0], command) == b"\xe0"
    assert reply(ask(program, request(0x4F, b"\5" + struct.pack("<II", 0, 256)))[0], 0x4F) == b"\xe0"
    assert reply(ask(program, request(0x4F))[0], 0x4F) == b"\xe0"

    # No answer to replies, to messages that want none, and to other addresses. Broken messages are told apart.
    good = request(0x01)
    silent = [request(0x01, attributes=0x80), request(0x01, attributes=0), request(0x01, receiver=0x1C01)]
    broken = [good[:-1], b"\0" + good[1:], good + b"\0", b"\0"]
    assert [size for size, _ in ask(program, *silent)] == [0] * len(silent)
    assert [size for size, _ in ask(program, *broken)] == [-1] * len(broken)
print("ok")
