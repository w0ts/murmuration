"""A made-up radio, and the listener that hears it: "this drone is on", signed, into Home's socket (rust/home/src/offers.rs).

radio.py ROOT ready        radio 1 is paired, "Swift 75" has the name "whoop" on it. Before Home starts
radio.py ROOT call NAME    five times a second, until ROOT/radio.pid is another one's or gone. NAME: "armed" the drone "whoop" is armed;
                           "elrs" only the ELRS Backpack is heard; "false" the key is another one
"""

import hashlib
import hmac
import os
import pathlib
import socket
import struct
import sys
import time

KEY = bytes(range(32))      # for tests: the one of the shared vectors
WHOOP = b"whoop"


def call(name: bytes, counter: int, flags: int, key: bytes) -> bytes:
    signed = struct.pack("<BBIBBB10s", 1, 1, counter, flags, 99, 0, name[:10])
    return b"\x1e\xff\xff\xff" + signed + hmac.new(key, signed, hashlib.sha256).digest()[:8]


def ready(root: pathlib.Path) -> None:
    home = root / "data/home"
    home.mkdir(parents=True, exist_ok=True)
    (home / "radios").write_text(f"radio=1|0|{KEY.hex()}\n")
    crafts = (pathlib.Path(__file__).parent / "aircraft").read_text()
    (home / "aircraft").write_text(crafts.replace("Swift 75\n", f"Swift 75\nradio={WHOOP.ljust(10, bytes(1)).hex()}\n"))


def heard(what: str, counter: int) -> bytes:
    if what == "elrs":
        return b"elrs on 1"
    name = WHOOP if what in ("armed", "false") else what.encode()
    return call(name, counter, 3 if what == "armed" else 1, bytes(32) if what == "false" else KEY)


def send(root: pathlib.Path, what: str) -> None:
    mine = root / "radio.pid"
    mine.write_text(str(os.getpid()))
    air = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    while mine.exists() and mine.read_text() == str(os.getpid()):
        try:
            # over a new start of this script, too, the counter goes up
            air.sendto(heard(what, int(time.time() * 10) & 0xFFFFFFFF), str(root / "run/home/drone.sock"))
        except (FileNotFoundError, ConnectionRefusedError):
            pass            # Home does not want any now
        time.sleep(0.2)


if __name__ == "__main__":
    where = pathlib.Path(sys.argv[1])
    if sys.argv[2] == "ready":
        ready(where)
    else:
        send(where, sys.argv[3])
