"""A network that has just appeared on another device, in the test's own container: does a packet from there reach port 7441,
one of DJI's? Prints "open" or "closed" and how long after the network came, at once and after the service has seen it. The device goes with this program's end."""
import socket
import struct
import subprocess
import time


def ip(*args):
    subprocess.run(["ip", *args], check=True)


def total(data):
    data += b"\0" * (len(data) % 2)
    s = sum(struct.unpack(f">{len(data) // 2}H", data))
    while s >> 16:
        s = (s & 0xFFFF) + (s >> 16)
    return ~s & 0xFFFF


HERE, THERE = "10.99.0.1", "10.99.0.2"
listener = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
listener.bind(("0.0.0.0", 7441))
listener.settimeout(0.3)
ip("link", "add", "new0", "type", "veth", "peer", "name", "new1")
try:
    ip("link", "set", "new1", "up")
    ip("link", "set", "new0", "up")
    ip("addr", "add", HERE + "/24", "dev", "new0")
    start = time.monotonic()
    mac = [bytes.fromhex(open(f"/sys/class/net/new{i}/address").read().strip().replace(":", "")) for i in (0, 1)]
    udp = struct.pack(">HHHH", 5000, 7441, 8 + 5, 0) + b"hello"
    head = struct.pack(">BBHHHBBH4s4s", 0x45, 0, 20 + len(udp), 1, 0, 64, 17, 0, socket.inet_aton(THERE), socket.inet_aton(HERE))
    head = head[:10] + struct.pack(">H", total(head)) + head[12:]
    wire = socket.socket(socket.AF_PACKET, socket.SOCK_RAW)
    wire.bind(("new1", 0))
    for wait in (0, 2.5):
        time.sleep(wait)
        wire.send(mac[0] + mac[1] + b"\x08\x00" + head + udp)
        try:
            said = "open" if listener.recv(9) == b"hello" else "other"
        except TimeoutError:
            said = "closed"
        print(said, f"{(time.monotonic() - start) * 1000:.0f} ms", end="; ")
finally:
    ip("link", "del", "new0")
