"""The "internet" of the kernel test, in a container of its own: every TCP and UDP port asked for answers, and port 53 gives
the address of any name below example.com. Usage: outside.py <IPv4> <IPv6>"""
import socket
import struct
import subprocess
import sys
import threading

V4, V6 = sys.argv[1:3]
# the names that are at the second address of each family
OTHER = b"\x05other"


def dns(data):
    end = 12
    while data[end]:
        end += data[end] + 1
    kind = data[end + 1 : end + 3]
    host = 11 if data[12:].startswith(OTHER) else 10
    if kind == b"\x00\x01":
        inside = socket.inet_aton(V4)[:3] + bytes([host])
    else:
        inside = socket.inet_pton(socket.AF_INET6, V6)[:15] + bytes([0x10 + host - 10])
    head = data[:2] + b"\x81\x80\x00\x01\x00\x01\x00\x00\x00\x00"
    return head + data[12 : end + 5] + b"\xc0\x0c" + kind + b"\x00\x01\x00\x00\x00\x09" + struct.pack(">H", len(inside)) + inside


def udp(port):
    s = socket.socket(socket.AF_INET6, socket.SOCK_DGRAM)
    s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
    # answers from the address that was asked
    s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_RECVPKTINFO, 1)
    s.bind(("::", port))
    while True:
        data, extra, _, who = s.recvmsg(2048, 256)
        try:
            answer = dns(data) if port == 53 else data
        except IndexError:
            continue
        s.sendmsg([answer], extra, 0, who)


def ask():
    """Calls back: "tcp 21" or "udp 9003" to who asks; the answer is whether anybody was there. With two addresses behind it:
    to the first, which is behind who asks, from the second."""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("0.0.0.0", 9001))
    while True:
        text, who = s.recvfrom(99)
        kind, port, *way = text.decode().split()
        if way:
            subprocess.run(["ip", "route", "replace", way[0], "via", who[0]], check=True)
            subprocess.run(["ip", "addr", "replace", way[1] + "/32", "dev", "lo"], check=True)
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM if kind == "tcp" else socket.SOCK_DGRAM) as c:
            c.settimeout(0.5)
            try:
                if way:
                    c.bind((way[1], 0))
                to = (way[0] if way else who[0], int(port))
                if way and kind == "udp":
                    # the answer may come from another address of the goggles
                    c.sendto(b"x", to)
                else:
                    c.connect(to)
                    c.send(b"x")
                answer = c.recv(9)
            except OSError:
                answer = b""
        s.sendto(b"open" if answer else b"closed", who)


def tcp(port):
    s = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
    s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("::", port))
    s.listen(64)

    def echo(c):
        with c:
            while data := c.recv(65536):
                c.sendall(data)

    while True:
        threading.Thread(target=echo, args=(s.accept()[0],), daemon=True).start()


for kind, ports in ((udp, (53, 9000)), (tcp, (80, 443, 8443))):
    for port in ports:
        threading.Thread(target=kind, args=(port,)).start()
threading.Thread(target=ask).start()
print("ready", flush=True)
