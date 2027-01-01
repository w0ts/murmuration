// Unix sockets inside the page. Home calls the core and answers the web page through them, as on the goggles; the other end is
// JavaScript (Module.lines). SPDX-License-Identifier: AGPL-3.0-or-later
addToLibrary({
  $LINES__deps: ['$FS'],
  $LINES__postset: 'LINES.init();',
  $LINES: {
    EAGAIN: 6, EINVAL: 28, ECONNREFUSED: 14, ENOTSUP: 138, O_NONBLOCK: 2048,
    served: new Map(),   // path -> (line) => void: JavaScript answers there
    ears: new Map(),     // path -> (bytes) => void: JavaScript hears what is sent there, one message at a time
    doors: new Map(),    // path -> door: Home listens there
    init() {
      Module['lines'] = {
        // `greet` gets each caller: { send(bytes), onbytes, onend }
        serve: (path, greet) => LINES.served.set(path, greet),
        hear: (path, what) => LINES.ears.set(path, what),
        // calls Home; null: it does not listen
        call(path) {
          const door = LINES.doors.get(path);
          if (!door) return null;
          const [ours, theirs] = LINES.pair();
          door.waiting.push(theirs);
          return LINES.outside(ours);
        },
      };
    },
    pair() {
      const end = () => ({ got: [], ended: false, tell: null });
      const [a, b] = [end(), end()];
      a.other = b;
      b.other = a;
      return [a, b];
    },
    // JavaScript's end of a line
    outside(end) {
      const line = {
        onbytes: null,
        onend: null,
        send(bytes) { end.other.got.push(bytes.slice()); },
        close() { end.other.ended = true; },
      };
      end.tell = () => {
        while (end.got.length) { const bytes = end.got.shift(); line.onbytes?.(bytes); }
        if (end.ended) line.onend?.();
      };
      return line;
    },
    path(at) {
      return UTF8ToString(at + 2);
    },
    open(end) {
      const socket = { end, path: null };
      const stream = FS.createStream({
        node: { mode: 0o140777, notifyListeners() {} }, flags: 2, seekable: false, socket,
        stream_ops: {
          // fstat: a lock that was closed can have had this number before (web/c/page.c looks)
          getattr(s) {
            const at = new Date(0);
            return { dev: 0, ino: 0x40000000 + s.fd, mode: s.node.mode, nlink: 1, uid: 0, gid: 0, rdev: 0, size: 0, atime: at, mtime: at, ctime: at, blksize: 4096, blocks: 0 };
          },
          read(s, to, at, room) {
            const e = s.socket.end;
            if (!e) throw new FS.ErrnoError(LINES.EINVAL);
            if (!e.got.length) {
              if (e.ended) return 0;
              throw new FS.ErrnoError(LINES.EAGAIN);   // also when it may wait: nothing can come meanwhile
            }
            const first = e.got[0], n = Math.min(room, first.length);
            to.set(first.subarray(0, n), at);
            if (n === first.length) e.got.shift(); else e.got[0] = first.subarray(n);
            return n;
          },
          write(s, from, at, n) {
            const e = s.socket.end;
            if (!e || e.other.ended && !e.other.tell) throw new FS.ErrnoError(LINES.ECONNREFUSED);
            e.other.got.push(new Uint8Array(from.buffer, from.byteOffset + at, n).slice());
            e.other.tell?.();
            return n;
          },
          ioctl(s, what, at) {
            // 21531 is FIONREAD, else FIONBIO: nothing here waits anyway
            if (what === 21531) HEAP32[at >> 2] = s.socket.end?.got.reduce((n, b) => n + b.length, 0) ?? 0;
            return 0;
          },
          close(s) {
            const { end: e, path } = s.socket;
            if (e) { e.other.ended = true; e.other.tell?.(); }
            if (path && LINES.doors.get(path)?.socket === s.socket) LINES.doors.delete(path);
          },
        },
      });
      return stream.fd;
    },
    // a system call gives its error as a number
    number(what) {
      try { return what(); } catch (e) { if (e instanceof FS.ErrnoError) return -e.errno; throw e; }
    },
    of(fd) {
      const socket = FS.getStream(fd)?.socket;
      if (!socket) throw new FS.ErrnoError(LINES.EINVAL);
      return socket;
    },
  },

  __syscall_socket__deps: ['$LINES'],
  __syscall_socket: (family, type, protocol, a, b, c) => family === 1 ? LINES.open(null) : -LINES.ENOTSUP,
  // how long it may wait: it never does
  __syscall_setsockopt: (fd, level, name, at, len, a) => 0,
  __syscall_connect__deps: ['$LINES'],
  __syscall_connect: (fd, addr, len, a, b, c) => LINES.number(() => {
    const greet = LINES.served.get(LINES.path(addr));
    if (!greet) return -LINES.ECONNREFUSED;
    const [ours, theirs] = LINES.pair();
    LINES.of(fd).end = ours;
    greet(LINES.outside(theirs));
    return 0;
  }),
  __syscall_bind__deps: ['$LINES'],
  __syscall_bind: (fd, addr, len, a, b, c) => LINES.number(() => {
    const socket = LINES.of(fd);
    socket.path = LINES.path(addr);
    LINES.doors.set(socket.path, { socket, waiting: [] });
    FS.writeFile(socket.path, '');   // the name is there, as the real one is
    return 0;
  }),
  __syscall_listen__deps: ['$LINES'],
  __syscall_listen: (fd, backlog, a, b, c, d) => 0,
  __syscall_accept4__deps: ['$LINES'],
  __syscall_accept4: (fd, addr, len, flags, a, b) => LINES.number(() => {
    const door = LINES.doors.get(LINES.of(fd).path);
    if (!door?.waiting.length) return -LINES.EAGAIN;
    if (len) HEAP32[len >> 2] = 0;   // the caller has no name
    return LINES.open(door.waiting.shift());
  }),
  __syscall_recvfrom__deps: ['$LINES'],
  __syscall_recvfrom: (fd, to, room, flags, addr, len) => LINES.number(() => {
    const e = LINES.of(fd).end;
    if (flags & 2 && e) {   // MSG_PEEK: it stays unread
      if (!e.got.length) return e.ended ? 0 : -LINES.EAGAIN;
      const bytes = e.got[0].subarray(0, room);
      HEAPU8.set(bytes, to);
      return bytes.length;
    }
    return FS.read(FS.getStream(fd), HEAP8, to, room);
  }),
  __syscall_sendto__deps: ['$LINES'],
  __syscall_sendto: (fd, from, n, flags, addr, len) => LINES.number(() => {
    if (addr) {   // the button sounds
      const hears = LINES.ears.get(LINES.path(addr));
      if (!hears) return -LINES.ECONNREFUSED;
      hears(HEAPU8.slice(from, from + n));
      return n;
    }
    LINES.of(fd);
    return FS.write(FS.getStream(fd), HEAP8, from, n);
  }),
});
