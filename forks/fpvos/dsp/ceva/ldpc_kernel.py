#!/usr/bin/env python3
"""
Error correction on the CEVA-XC4500: the layered min-sum decoder of service/ar8030_ldpc.c for two code words at once.

A 32-bit lane holds the same bit of both words (int16 each), 6 vectors a column of 96. So a turned column begins at a multiple of 4
bytes, which a vector load can do. Each column lies twice in a row, so the turned one is in one piece. It stays as the last row
of a pass turned it, and starts that way, so every pass is the same: tables() has the addresses.

Nothing is clamped: a message is at most 3500 and a
column has at most 6, so a sum stays within 127 + 21000.

SPDX-License-Identifier: AGPL-3.0-or-later
"""
from __future__ import annotations

import pathlib
import random
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / "sdk"))
import ceva_asm as ca  # noqa: E402

Z, COLS, VECS = 96, 24, 6
COL = 2 * VECS * 64             # bytes a column takes: it lies there twice
CAP = 4000                      # a value counts as this at most
LESS = {"r12": 3, "r34": 2, "r23": 2}   # what a row says counts by 1/2^this less: k_code[].less in ar8030_ldpc.c


def base_matrices() -> dict[str, list[list[int]]]:
    """Rates 1/2, 3/4 and 2/3, from the C decoder."""
    s = (HERE.parents[1] / "service" / "ar8030_ldpc.c").read_text()
    out = {}
    for rate, name in (("r12", "k_base"), ("r34", "k_base34"), ("r23", "k_base23")):
        b = re.search(name + r"\[[^=]*= \{\n(.*?)\n\};", s, re.S).group(1)
        out[rate] = [[int(v) for v in re.findall(r"-?\d+", line)] for line in b.split("\n")]
        assert all(len(r) == COLS for r in out[rate])
    return out


def frames(base: list[list[int]]) -> list[int]:
    """How far each column is turned between passes: as its last row leaves it."""
    return [[r[c] for r in base if r[c] >= 0][-1] for c in range(COLS)]


def tables(base: list[list[int]], llr: int) -> tuple[list[int], list[int]]:
    """Words for the decoder and the check. Decoder, for each row: its edges, where each one's column is read, where it is written.
    Check, for each row: its edges, where each is read."""
    now = frames(base)
    start = list(now)
    dec, chk = [], []
    for r in base:
        cols = [c for c in range(COLS) if r[c] >= 0]
        dec += [len(cols) - 1] + [llr + c * COL + 4 * ((r[c] - now[c]) % Z) for c in cols] + [llr + c * COL for c in cols]
        chk += [len(cols) - 1] + [llr + c * COL + 4 * ((r[c] - start[c]) % Z) for c in cols]
        for c in cols:
            now[c] = r[c]
    assert now == start
    return dec, chk


class NoRegister(Exception):
    pass


class Sched:
    """Straight-line vector code: operations on values, put into packets by the longest way to the end, registers given on the way.
    Schedules VB ALU/shift/minmax, VA 16-bit add/sub (`enc_va_add16`) in parallel with VB, and up to two vector memory ops (or a store
    and a load). Loads and stores through one pointer keep their order. `beside`: beside a VA.vmpyxp product, allows a non-tailed VB
    ALU/shift/minmax op and one LS0 load or store (src % 4 == 0), matching CEVA-XC4500 single-0x38E0-tail encoding."""
    beside = False
    use_va_alu = True
    loop_tail = False
    LAT = {"vxor": 2, "vmin16": 2, "vmax16": 2, "ld": 1, "mul": 5, "vabs16": 5}
    SHIFT = {"vshiftw": lambda v, vc, d: ca.enc_vb_vshiftw(v, vc, d), "lshiftw": lambda v, vc, d: ca.enc_vb_vshiftw(v, vc, d, logical=True),
             "lshift": lambda v, vc, d: ca.enc_vb_vshift(v, vc, d, logical=True), "ashift": lambda v, vc, d: ca.enc_vb_vshift(v, vc, d)}

    def __init__(self, regs: list[str]) -> None:
        self.regs, self.ops, self.extra, self.end, self.plain = regs, [], {}, None, set()
        self.used_tail = False

    def _op(self, kind: str, *args, out: bool = True) -> int:
        self.ops.append((kind, args, out))
        return len(self.ops) - 1

    def ld(self, ptr: int) -> int:
        return self._op("ld", ptr)

    def st(self, v: int, ptr: int) -> None:
        self._op("st", v, ptr, out=False)

    def alu(self, op: str, x, y) -> int:
        return self._op(op, x, y)

    def vabs16(self, x) -> int:
        """16-wide packed int16 abs on VA (`VA.vabs16{8op}`, 0 tail, all 16 vregs)."""
        return self._op("vabs16", x)

    def shr(self, x: int, vc: int, how: str = "vshiftw") -> int:
        return self._op(how, x, vc)

    def mul(self, x: int, by: str | int, conj: bool = True) -> int:
        """x times the conjugate of a constant in vi0..vi11, or of a value; or times that itself."""
        i = self._op("mul", x, by)
        if not conj:
            self.plain.add(i)
        return i

    def scalar(self, unit: str, enc, after=(), before_end: int = 0) -> int:
        """An encoder (given the LS unit, if it is a load) for "ls", "sc" or "m"; `after`: (operation, packets between)."""
        self.ops.append(("scalar", (unit, enc, tuple(after), before_end), False))
        return len(self.ops) - 1

    def need(self, i: int, after: int, dist: int) -> None:
        self.extra.setdefault(i, []).append((after, dist))

    def run(self, a: ca.CevaAsm, seed: int = 0, keep: int = 5) -> int:
        """`seed` shuffles the order a little, `keep` registers are not for loads: search() finds the best pair."""
        ops, n = list(self.ops), len(self.ops)
        rnd = random.Random(seed)
        val = lambda i: [x for x in (ops[i][1][:1] if ops[i][0] in ("st", "vabs16") or ops[i][0] in self.SHIFT else () if ops[i][0] in ("ld", "scalar") else ops[i][1])
                         if isinstance(x, int)]
        users = [[] for _ in range(n)]
        for i in range(n):
            for x in val(i):
                users[x].append(i)
        order, last = {}, {}
        for i, (k, args, _) in enumerate(ops):
            if k in ("ld", "st"):
                p = args[0] if k == "ld" else args[1]
                if p in last:
                    order[i] = last[p]
                last[p] = i
        extra = {i: (list(ops[i][1][2]) if ops[i][0] == "scalar" else []) + self.extra.get(i, []) for i in range(n)}
        va_add_ops: set[int] = set()

        def lat(prod: int, cons_kind: str = "") -> int:
            pk = ops[prod][0]
            if cons_kind == "st":
                return 4 if pk == "mul" else 1
            if prod in va_add_ops or pk in ("mul", "vabs16"):
                return 5
            return self.LAT.get(pk, 3)

        prio = [0] * n
        after = {v: k for k, v in order.items()}
        for i in reversed(range(n)):
            prio[i] = max([prio[u] + lat(i, ops[u][0]) for u in users[i]] + ([prio[after[i]] + 1] if i in after else []) + [1])
        for i in range(n):                      # what vector code waits for goes first
            if ops[i][0] == "scalar":
                prio[i] = 1000 if not ops[i][1][2] or ops[i][1][3] == 0 else 500
        if seed:
            prio = [p + rnd.uniform(0, 1 + seed % 12) for p in prio]
        when, reg = {}, {}
        free = {r: 0 for r in self.regs}            # register: from which packet on it may be written
        left = [len(u) for u in users]
        t, packets = 0, []

        def encode_pkt(pkt_items: list[int]) -> list[list[int]]:
            enc: list[list[int]] = []
            has_st = any(ops[x][0] == "st" for x in pkt_items)
            has_sc_ls = any(ops[x][0] == "scalar" and ops[x][1][0] == "ls" for x in pkt_items)
            unit = 1 if (has_st or has_sc_ls) else 0

            def rank(x: int) -> int:
                k = ops[x][0]
                if k == "st":
                    return 0
                if k in ("mul", "vabs16") or x in va_add_ops:
                    return 1
                if k == "scalar":
                    return 3
                if k == "ld":
                    return 4
                return 2

            for x in sorted(pkt_items, key=rank):
                k, args, _ = ops[x]
                nm = lambda y: reg[y] if isinstance(y, int) else y
                if k == "scalar":
                    enc.append(args[1](0) if args[0] == "ls" else args[1]())
                elif k == "ld":
                    enc.append(ca.enc_vlddw(args[0], reg[x], mode="s0", unit=unit))
                    unit += 1
                elif k == "st":
                    enc.append(ca.enc_vstdw(reg[args[0]], args[1], mode="s0"))
                elif k in self.SHIFT:
                    enc.append(self.SHIFT[k](reg[args[0]], args[1], reg[x]))
                elif k == "mul":
                    enc.append(ca.enc_va_vmpyxp(reg[args[0]], nm(args[1]), reg[x], conj=x not in self.plain))
                elif k == "vabs16":
                    enc.append(ca.enc_va_vabs16(nm(args[0]), reg[x]))
                elif x in va_add_ops:
                    enc.append(ca.enc_va_add16(nm(args[0]), nm(args[1]), reg[x], minus=k == "vsub16"))
                elif k in ca.VB_MINMAX:
                    enc.append(ca.enc_vb_minmax(k, nm(args[0]), nm(args[1]), reg[x]))
                else:
                    enc.append(ca.enc_vb_alu(k, nm(args[0]), nm(args[1]), reg[x]))
            return enc

        while len(when) < n:
            ready = sorted((i for i in range(n) if i not in when and all(x in when and when[x] + lat(x, ops[i][0]) <= t for x in val(i))
                            and (i not in order or when.get(order[i], t) < t)
                            and all(x in when and when[x] + d <= t for x, d in extra[i])), key=lambda i: (-prio[i], i))
            vb = store = loads = wide = sc = m = va_mul = va_alu = 0
            pkt: list[int] = []
            for i in ready:
                k, args, out = ops[i]
                if k == "scalar":
                    unit = args[0]
                    if wide or va_mul or (unit == "ls" and (store or loads >= 2)) or (unit == "sc" and sc) or (unit == "m" and m):
                        continue
                    cand_enc = encode_pkt(pkt + [i])
                    if sum(map(len, cand_enc)) > 8 + (1 if va_alu else 0):
                        continue
                    try:
                        ca.bundle_vliw(cand_enc, 0)
                    except ValueError:
                        continue
                    when[i] = t
                    loads, sc, m = loads + (unit == "ls"), sc + (unit == "sc"), m + (unit == "m")
                    pkt.append(i)
                    continue
                if k == "ld" and (loads + store >= 2 or (va_mul and loads + store >= 1)):
                    continue
                if k == "st" and (store or loads >= 2 or (va_mul and loads >= 1)):
                    continue
                use_va_here = False
                if k == "mul":
                    if va_mul or va_alu or (not self.beside and (vb or pkt)):
                        continue
                    if self.beside and (sc or m or loads + store > 1 or wide):
                        continue
                elif k == "vabs16":
                    if va_mul or va_alu:
                        continue
                    use_va_here = True
                elif k not in ("ld", "st"):
                    can_va_add = self.use_va_alu and k in ("vadd16", "vsub16") and not va_mul and not va_alu
                    if vb:
                        if not can_va_add:
                            continue
                        use_va_here = True
                    if not use_va_here and can_va_add:
                        n0 = ca.resolve_vreg(reg[args[0]] if isinstance(args[0], int) else args[0])
                        n1 = ca.resolve_vreg(reg[args[1]] if isinstance(args[1], int) else args[1])
                        if (k == "vsub16" and n1 >= 8) or (k == "vadd16" and n0 >= 8 and n1 >= 8):
                            use_va_here = True
                num = [ca.resolve_vreg(reg[x] if isinstance(x, int) else x) for x in args
                       if not ((k in ("ld", "st") or k in self.SHIFT) and x is not args[0])] if k != "ld" else []
                if not use_va_here and k in ("vadd16", "vadd32", "vand", "vxor") and num[1] >= 8 > num[0]:
                    ops[i] = (k, args[::-1], out)
                    args = ops[i][1]
                    num.reverse()
                long = (not use_va_here and k in ("vadd16", "vadd32", "vsub16", "vand", "vxor") and num[1] >= 8) or (k == "mul" and not self.beside)
                if (long and pkt) or (wide and k in ("st", "ld", "mul")) or (va_mul and k == "st" and num[0] % 4):
                    continue
                if va_mul and not use_va_here and k not in ("ld", "st", "mul") and (k in ("lshift", "ashift") or long):
                    continue
                chosen_r = None
                if out:
                    need_vi = k in ("ld", "mul") or any(ops[u][0] == "mul" for u in users[i])
                    need_low = any(ops[u][0] in ca.VB_MINMAX for u in users[i])
                    can = [r for r, f in free.items() if f <= t
                           and (not need_vi or not r.startswith("vo"))
                           and (not need_low or ca.resolve_vreg(r) < 8)]
                    if len([r for r, f in free.items() if f <= t]) <= (keep if k == "ld" else 0) or not can:
                        continue
                    stored = any(ops[u][0] == "st" for u in users[i])
                    second = any(ops[u][0] == "vsub16" and ops[u][1][1] == i for u in users[i])
                    can.sort(key=lambda r: ((ca.resolve_vreg(r) % 4 == 0) == stored, (ca.resolve_vreg(r) < 8) == second, -free[r]), reverse=True)
                    for r in can:
                        reg[i] = r
                        if use_va_here:
                            va_add_ops.add(i)
                        cand_enc = encode_pkt(pkt + [i])
                        ok = sum(map(len, cand_enc)) <= 8 + (1 if (va_alu or use_va_here) else 0)
                        if ok:
                            try:
                                ca.bundle_vliw(cand_enc, 0)
                            except ValueError:
                                ok = False
                        if use_va_here:
                            va_add_ops.discard(i)
                        del reg[i]
                        if ok:
                            chosen_r = r
                            break
                    if chosen_r is None:
                        continue
                else:
                    cand_enc = encode_pkt(pkt + [i])
                    if sum(map(len, cand_enc)) > 8 + (1 if va_alu else 0):
                        continue
                    try:
                        ca.bundle_vliw(cand_enc, 0)
                    except ValueError:
                        continue
                if chosen_r is not None:
                    reg[i], free[chosen_r] = chosen_r, 1 << 30
                if use_va_here:
                    if k != "vabs16":
                        va_add_ops.add(i)
                    va_alu += 1
                elif k == "mul":
                    va_mul += 1
                elif k not in ("ld", "st"):
                    vb += 1
                    wide += long
                else:
                    store += k == "st"
                    loads += k == "ld"
                when[i] = t
                pkt.append(i)
            for i in pkt:
                for x in val(i):
                    left[x] -= 1
                    if not left[x]:
                        free[reg[x]] = t + 1
            packets.append(encode_pkt(pkt))
            t += 1
            if t > 400:
                raise NoRegister
        # What the scalar operations set for the next pass is ready in time; with `loop_tail=True`,
        # the last 2 real packets fill the SQ.bkrep delay slots (zero trailing NOPs!).
        use_tail = bool(self.end and self.loop_tail)
        pad_sub = 0 if use_tail else 2
        wait = max([when[i] + ops[i][1][3] - pad_sub for i in range(n) if ops[i][0] == "scalar" and ops[i][1][3]]
                   + [when[i] + (5 - pad_sub) for i in range(n) if i in va_add_ops or ops[i][0] in ("mul", "vabs16")] + [0])
        packets += [[]] * max(0, wait - t)
        if use_tail:
            # Verify end_label (at packets[-3]) is >= 16 B from loop start (silicon SQ.bkrep rule).
            if len(packets) >= 4:
                pre_bytes = sum(2 * (len(ca.bundle_vliw(enc, 0)) if enc else 1) for enc in packets[:-3])
                use_tail = pre_bytes >= 16
            else:
                use_tail = False
        self.used_tail = use_tail
        end_at = (len(packets) - 3) if use_tail else (len(packets) - 1)
        for i, enc in enumerate(packets):
            if i == end_at and self.end:
                a.label(self.end)
            if enc:
                a.pkt(*enc)
            else:
                a.nop(1)
        return len(packets)


FREE = [f"vi{i}" for i in range(12)] + [f"vo{i}" for i in range(4)]

# Scalar accumulators for `emit_pass`: r6 = decoder table, a12 = row count, vc1 = -LESS.
A_W0, A_W1 = 0, 1         # table words
A_A0, A_A1 = 2, 3         # llr copy-0 addresses
A_B0, A_B1 = 4, 5         # llr copy-1 addresses / scratch
A_VOFF, A_VOFF_HI = 6, 7  # 0/128/256 and 384/512/640
A_VALSA, A_VALSQ = 8, 9   # vals_a, vals_q base
A_LOOP_N = 10             # (deg >> 1) - 2 in {1, 3, 5}
A_MID_BASE = 11           # p.mid base
A_ROWS = 12               # caller input: row count
A_ONE = 13                # constant 1
A_TMP = 14                # scratch / mid_ptr in Phase B
A_MID_STEP = 15           # constant 6 * 64 = 384


class Place:
    """Where the decoder's memory is. All in 64-byte vectors except the tables.
    `vals_a` and `vals_q` are 4x64B-bank-phased at `(b_s + 1) & 3` and `(b_s + 2) & 3` against `said`
    so simultaneous LS0(vals) || LS1(said) never hits the same 64B DMEM bank.
    With `said`, `low` and `mid` given, arrays are spread across the 128 KiB DMEM blocks (s2-docs ch. 11):
    `llr`, `cap` and `sums` below 0x20000; `said`, `vals_a` and `vals_q` above it; `mid` at the fourth block's end."""
    def __init__(self, llr: int, work: int, said: int | None = None, low: int | None = None, mid: int | None = None) -> None:
        self.llr = llr                          # 24 columns, each twice
        align_bank = lambda addr, want: addr + (((want - ((addr >> 6) & 3)) & 3) * 64)
        if said is not None:
            self.said = said                    # 88 edges * 6 vectors (33,792 B)
            b_s = (self.said >> 6) & 3
            self.vals_a = align_bank(self.said + 88 * VECS * 64, (b_s + 1) & 3)   # 15 edges * 6 vecs (|q|)
            self.vals_q = align_bank(self.vals_a + 15 * VECS * 64, (b_s + 2) & 3) # 15 edges * 6 vecs (q)
            self.vals_end = self.vals_q + 15 * VECS * 64
            self.cap = low                                                         # 1 vec of CAP (4000)
            self.sums = self.cap + 64                                              # 1 vec for emit_check
            self.first = self.cap                                                  # compatibility alias
            self.mid = self.sums + 64 if mid is None else mid                      # 3 vp * 6 vecs = 1,152 B
            self.end = self.sums + 64 + (3 * 6 * 64 if mid is None else 0)
            assert all(x % 64 == 0 for x in (said, low, self.mid))
            block = lambda lo, hi: {lo >> 17, (hi - 1) >> 17}
            assert mid is None or block(self.mid, self.mid + 3 * 6 * 64).isdisjoint(block(low, self.end) | block(self.vals_a, self.vals_end))
            assert block(self.vals_a, self.vals_end).isdisjoint(block(low, self.end) | block(llr, llr + 24 * COL))
            return
        self.said = work                        # 88 edges * 6 vectors (33,792 B)
        b_s = (self.said >> 6) & 3
        self.vals_a = align_bank(self.said + 88 * VECS * 64, (b_s + 1) & 3)       # 15 edges * 6 vecs (|q|)
        self.vals_q = align_bank(self.vals_a + 15 * VECS * 64, (b_s + 2) & 3)     # 15 edges * 6 vecs (q)
        self.vals_end = self.vals_q + 15 * VECS * 64
        self.mid = (self.vals_end + 63) & ~63                                      # 3 vp * 6 vecs = 1,152 B
        self.cap = self.mid + 3 * 6 * 64                                           # 1 vec of CAP (4000)
        self.sums = self.cap + 64                                                  # 1 vec for emit_check
        self.first = self.cap                                                      # compatibility alias
        self.end = self.sums + 64

    def consts(self) -> dict[int, int]:
        return {}


def emit_check(a: ca.CevaAsm, label: str, base: list[list[int]], p: Place) -> None:
    """a0 = how many checks fail: the low half's word, the high half's << 16.
    Processes edge pairs at 4.5 pkts/edge using LS0->vo2/vo3 + VM.vxor->vi0 || LS1->vi1 + VB.vxor,
    continuous (r0, r1) <-> (r2, r3) pointer ping-pong across rows, SC.mov #imm12 intra-row jumps,
    and overlapped M0/M1 + SC row-start address generation from base accumulators a0..a7."""
    _, chk = tables(base, p.llr)
    rows, i = [], 0
    while i < len(chk):
        rows.append(chk[i + 1:i + 2 + chk[i]])
        i += 2 + chk[i]

    row_configs = []
    pair_parity = 0
    for r in rows:
        e0, rest = r[0], r[1:]
        np = len(rest) // 2
        odd_e = rest[-1] if len(rest) % 2 else None
        pe = rest[:2 * np]
        slots_p = [(pair_parity + idx) % 2 for idx in range(np)]
        n0 = slots_p.count(0)
        n1 = slots_p.count(1)
        sA0, sB0 = pe[0:n0], pe[n0:2 * n0]
        sA1, sB1 = pe[2 * n0:2 * n0 + n1], pe[2 * n0 + n1:2 * np]
        pairs = []
        i0 = i1 = 0
        for sp in slots_p:
            if sp == 0:
                pairs.append((0, sA0[i0], 1, sB0[i0]))
                i0 += 1
            else:
                pairs.append((2, sA1[i1], 3, sB1[i1]))
                i1 += 1
        pair_parity = (pair_parity + np) % 2
        streams = {0: [], 1: [], 2: [], 3: []}
        for pA, aA, pB, aB in pairs:
            streams[pA].append(aA)
            streams[pB].append(aB)
        spare = [6, 7]
        stream_ptrs = {}
        init_loads = [(4, e0)]
        for p_id in (0, 1, 2, 3):
            seq = streams[p_id]
            if not seq:
                continue
            cur_p = p_id
            init_loads.append((cur_p, seq[0]))
            items = []
            for j, addr in enumerate(seq):
                if j + 1 < len(seq):
                    d = seq[j + 1] - (addr + 5 * 64)
                    if -2048 <= d <= 2047:
                        items.append((cur_p, addr, d))
                    elif spare:
                        nxt_p = spare.pop(0)
                        init_loads.append((nxt_p, seq[j + 1]))
                        items.append((cur_p, addr, None))
                        cur_p = nxt_p
                    else:
                        items.append((cur_p, addr, ("reload", seq[j + 1])))
                else:
                    items.append((cur_p, addr, None))
            stream_ptrs[p_id] = items
        if odd_e is not None:
            init_loads.append((5, odd_e))
        row_configs.append((e0, pairs, odd_e, stream_ptrs, init_loads))

    a.label(label)
    a.vmovi(-15, 2)
    a.mov32_r(64, "s0")
    a.mov32_d(p.llr, 0)
    a.mov32_d(COL, 8)
    a.mov32_d(2 * COL, 9)
    a.mov32_d(256, 10)
    a.mov32_d(3 * COL, 11)
    r0_inits = row_configs[0][4]
    for r_id, addr in r0_inits:
        a.mov32_r(addr, r_id)

    pkts: list[dict] = []

    def ensure(t: int) -> None:
        while len(pkts) <= t:
            pkts.append({})

    def can_put(t: int, key: str, words: int = 2) -> bool:
        if t < 0:
            return False
        ensure(t)
        if "solo" in pkts[t] or key in pkts[t]:
            return False
        return sum(len(v) for v in pkts[t].values()) + words <= 8

    def put(t: int, key: str, enc: list[int]) -> None:
        ensure(t)
        assert "solo" not in pkts[t] and key not in pkts[t], (t, key, pkts[t])
        pkts[t][key] = enc
        assert sum(len(v) for v in pkts[t].values()) <= 8, (t, pkts[t])

    put(0, "vb", ca.enc_vb_vclr("vo0"))
    put(1, "vb", ca.enc_vb_vclr("vo1"))

    base_ready = {0: 0}
    a_free = {k: 0 for k in range(12, 16)}
    ptr_last_use = {r: -10 for r in range(8)}
    ptr_ready = {r: -10 for r in range(8)}
    for idx_r, (r_id, _) in enumerate(r0_inits):
        ptr_ready[r_id] = 3 - (len(r0_inits) - idx_r)
    s_read_t = {"s1": -10, "s2": -10, "s3": -10}

    def schedule_bases(t_start: int) -> None:
        def place_m(lo: int, fn0, fn1) -> int:
            t = lo
            while True:
                if can_put(t, "m0") and can_put(t, "m1") and sum(len(v) for v in pkts[t].values()) + 4 <= 8:
                    put(t, "m0", fn0(0))
                    put(t, "m1", fn1(1))
                    return t
                t += 1

        t1 = place_m(t_start, lambda u: ca.enc_add(0, 11, 1, unit=u), lambda u: ca.enc_add(11, 11, 15, unit=u))
        base_ready[1] = t1 + 5
        t2 = place_m(t1 + 5, lambda u: ca.enc_add(0, 15, 2, unit=u), lambda u: ca.enc_add(1, 15, 3, unit=u))
        base_ready[2] = base_ready[3] = t2 + 5
        t3 = place_m(t2 + 5, lambda u: ca.enc_add(2, 15, 4, unit=u), lambda u: ca.enc_add(3, 15, 5, unit=u))
        base_ready[4] = base_ready[5] = t3 + 5
        t4 = place_m(t3 + 5, lambda u: ca.enc_add(4, 15, 6, unit=u), lambda u: ca.enc_add(5, 15, 7, unit=u))
        base_ready[6] = base_ready[7] = t4 + 5
        a_free[15] = t4 + 1

    def schedule_mov12(delta: int, last_load_t: int, preferred_ts: list[int]) -> str:
        for sname in ("s1", "s2", "s3"):
            lo = max(s_read_t[sname] + 1, 0)
            hi = last_load_t - 3
            for t in preferred_ts + list(range(hi, lo - 1, -1)):
                if lo <= t <= hi and can_put(t, "sc"):
                    put(t, "sc", ca.enc_mov12_r(delta, sname))
                    s_read_t[sname] = last_load_t
                    return sname
        raise RuntimeError(f"no sc slot for delta={delta} at {last_load_t}")

    def schedule_load_ptr(r_id: int, addr: int) -> None:
        off = addr - p.llr
        col, rem = divmod(off, COL)
        base_a, col_mod = col // 3, col % 3
        ops = []
        if col_mod == 1:
            ops.append((False, lambda s, d, u: ca.enc_add(s, 8, d, unit=u)))
        elif col_mod == 2:
            ops.append((False, lambda s, d, u: ca.enc_add(s, 9, d, unit=u)))
        if rem >= 256:
            ops.append((False, lambda s, d, u: ca.enc_add(s, 10, d, unit=u)))
            rem -= 256
        if rem > 0:
            r_imm = rem
            ops.append((True, lambda s, d, u, ri=r_imm: ca.enc_add_imm(s, ri, d)))
        if not ops:
            t_sc = max(ptr_last_use[r_id] + 1, base_ready[base_a] - 1, 0)
            while not can_put(t_sc, "sc"):
                t_sc += 1
            put(t_sc, "sc", ca.enc_mov_a_to_sc(base_a, f"r{r_id}"))
            ptr_ready[r_id] = t_sc + 3
            return
        tmp = min(a_free, key=lambda k: a_free[k])
        t = max(a_free[tmp], base_ready[base_a])
        src = base_a
        last_is_imm = False
        for is_imm, fn in ops:
            while True:
                if not is_imm and can_put(t, "m1"):
                    put(t, "m1", fn(src, tmp, 1))
                    break
                if can_put(t, "m0"):
                    put(t, "m0", fn(src, tmp, 0))
                    break
                t += 1
            src = tmp
            last_is_imm = is_imm
            t += 5
        t_sc = max(t - (0 if last_is_imm else 1), ptr_last_use[r_id] + 1)
        while not can_put(t_sc, "sc"):
            t_sc += 1
        put(t_sc, "sc", ca.enc_mov_a_to_sc(tmp, f"r{r_id}"))
        a_free[tmp] = t_sc + 1
        ptr_ready[r_id] = t_sc + 3

    va_free_t = {"vo0": 3, "vo1": 4}
    acc_last_write = [-10] * 6
    cur_t = 0
    for n, (e0, pairs, odd_e, stream_ptrs, init_loads) in enumerate(row_configs):
        if n > 0:
            order_init = sorted(init_loads, key=lambda x: (0 if x[0] == 4 else 1 if x[0] in (pairs[0][0], pairs[0][2]) else 2 if x[0] != 5 else 3))
            for r_id, addr in order_init:
                schedule_load_ptr(r_id, addr)
        pending_va = []
        shift_dsts = ["vi2", "vi3", "vi4", "vi5", "vi2", "vi3"]
        t_k = max(cur_t, ptr_ready[4])
        e0_ts = []
        for k in range(6):
            t_k = max(t_k, acc_last_write[k] + 2)
            if n > 0 and k == 3:
                t_k = max(t_k, e0_ts[0] + 3, va_free_t["vo0"])
            if n > 0 and k == 4:
                t_k = max(t_k, e0_ts[1] + 3, va_free_t["vo1"])
            while True:
                need_w = 2 if n == 0 else (6 if k in (3, 4) else 4)
                ok = can_put(t_k, "ls1") and (n == 0 or can_put(t_k, "vb")) and (not (n > 0 and k in (3, 4)) or can_put(t_k, "va"))
                if ok and sum(len(v) for v in pkts[t_k].values()) + need_w <= 8:
                    break
                t_k += 1
            if n > 0:
                put(t_k, "vb", ca.enc_vb_vshiftw(f"vi{6 + k}", 2, shift_dsts[k], logical=True))
                put(t_k, "ls1", ca.enc_vlddw(4, f"vi{6 + k}", mode="s0", unit=1))
                if k == 3:
                    put(t_k, "va", ca.enc_va_add16("vo0", "vi2", "vo0", minus=False))
                    va_free_t["vo0"] = t_k + 5
                elif k == 4:
                    put(t_k, "va", ca.enc_va_add16("vo1", "vi3", "vo1", minus=False))
                    va_free_t["vo1"] = t_k + 5
            else:
                put(t_k, "ls1", ca.enc_vlddw(4, f"vi{6 + k}", mode="s0", unit=1))
            acc_last_write[k] = t_k
            e0_ts.append(t_k)
            t_k += 1
        ptr_last_use[4] = e0_ts[5]
        if n > 0:
            pending_va = [(e0_ts[2] + 3, "vo0", "vi4"), (e0_ts[3] + 3, "vo1", "vi5"),
                          (e0_ts[4] + 3, "vo0", "vi2"), (e0_ts[5] + 3, "vo1", "vi3")]

        p_base = e0_ts[0] + 1 if n > 0 else e0_ts[0]
        idx_map = {0: 0, 1: 0, 2: 0, 3: 0}
        for pidx, (bA, _, bB, _) in enumerate(pairs):
            pA, aA, jA = stream_ptrs[bA][idx_map[bA]]
            idx_map[bA] += 1
            pB, aB, jB = stream_ptrs[bB][idx_map[bB]]
            idx_map[bB] += 1
            p_base = max(p_base, ptr_ready[pA], ptr_ready[pB] - 1)
            req_d = 1 if pidx == 0 else 2
            p_base = max(p_base,
                         acc_last_write[0] + req_d - 6, acc_last_write[1] + req_d - 10, acc_last_write[2] + req_d - 14,
                         acc_last_write[3] + req_d - 8, acc_last_write[4] + req_d - 9, acc_last_write[5] + req_d - 13)

            def pair_fits(pb: int) -> bool:
                by_t: dict[int, list[str]] = {}
                for dt, k in ((0, "ls0"), (1, "ls0"), (2, "ls0"), (3, "ls0"), (6, "ls0"), (7, "ls0"),
                              (2, "vm"), (6, "vm"), (10, "vm"),
                              (7, "ls1"), (8, "ls1"), (10, "ls1"), (11, "ls1"), (12, "ls1"), (13, "ls1"),
                              (6, "vb"), (8, "vb"), (9, "vb"), (10, "vb"), (11, "vb"), (12, "vb"), (13, "vb"), (14, "vb"), (15, "vb")):
                    by_t.setdefault(pb + dt, []).append(k)
                for t, ks in by_t.items():
                    if t < 0:
                        return False
                    ensure(t)
                    if "solo" in pkts[t] or any(k in pkts[t] for k in ks):
                        return False
                    if sum(len(v) for v in pkts[t].values()) + 2 * len(ks) > 8:
                        return False
                return True

            while not pair_fits(p_base):
                p_base += 1
            put(p_base + 0, "ls0", ca.enc_vlddw(pA, "vo2", mode="s0", unit=0))
            put(p_base + 1, "ls0", ca.enc_vlddw(pB, "vo3", mode="s0", unit=0))
            put(p_base + 2, "vm", ca.enc_vm_vxor("vo2", "vo3", "vi0"))
            put(p_base + 2, "ls0", ca.enc_vlddw(pA, "vo2", mode="s0", unit=0))
            put(p_base + 3, "ls0", ca.enc_vlddw(pB, "vo3", mode="s0", unit=0))
            put(p_base + 6, "vm", ca.enc_vm_vxor("vo2", "vo3", "vi0"))
            put(p_base + 6, "ls0", ca.enc_vlddw(pA, "vo2", mode="s0", unit=0))
            put(p_base + 6, "vb", ca.enc_vb_alu("vxor", "vi6", "vi0", "vi6"))
            put(p_base + 7, "ls0", ca.enc_vlddw(pB, "vo3", mode="s0", unit=0))
            put(p_base + 7, "ls1", ca.enc_vlddw(pA, "vi1", mode="s0", unit=1))
            put(p_base + 8, "ls1", ca.enc_vlddw(pA, "vi1", mode="s0", unit=1))
            put(p_base + 8, "vb", ca.enc_vb_alu("vxor", "vi9", "vi1", "vi9"))
            put(p_base + 9, "vb", ca.enc_vb_alu("vxor", "vi10", "vi1", "vi10"))
            put(p_base + 10, "vm", ca.enc_vm_vxor("vo2", "vo3", "vi0"))
            put(p_base + 10, "ls1", ca.enc_vlddw(pB, "vi1", mode="s0", unit=1))
            put(p_base + 10, "vb", ca.enc_vb_alu("vxor", "vi7", "vi0", "vi7"))
            put(p_base + 11, "ls1", ca.enc_vlddw(pB, "vi1", mode="s0", unit=1))
            put(p_base + 11, "vb", ca.enc_vb_alu("vxor", "vi9", "vi1", "vi9"))
            mA = schedule_mov12(jA, p_base + 12, [p_base + 5, p_base + 4, p_base + 1]) if isinstance(jA, int) else "s0"
            put(p_base + 12, "ls1", ca.enc_vlddw(pA, "vi1", mode=mA, unit=1))
            put(p_base + 12, "vb", ca.enc_vb_alu("vxor", "vi10", "vi1", "vi10"))
            mB = schedule_mov12(jB, p_base + 13, [p_base + 9, p_base + 5, p_base + 4]) if isinstance(jB, int) else "s0"
            put(p_base + 13, "ls1", ca.enc_vlddw(pB, "vi1", mode=mB, unit=1))
            put(p_base + 13, "vb", ca.enc_vb_alu("vxor", "vi11", "vi1", "vi11"))
            put(p_base + 14, "vb", ca.enc_vb_alu("vxor", "vi8", "vi0", "vi8"))
            put(p_base + 15, "vb", ca.enc_vb_alu("vxor", "vi11", "vi1", "vi11"))
            ptr_last_use[pA] = p_base + 12
            ptr_last_use[pB] = p_base + 13
            ptr_ready[pA] = p_base + 13
            ptr_ready[pB] = p_base + 14
            if isinstance(jA, tuple):
                schedule_load_ptr(pA, jA[1])
            if isinstance(jB, tuple):
                schedule_load_ptr(pB, jB[1])
            acc_last_write = [p_base + 6, p_base + 10, p_base + 14, p_base + 11, p_base + 12, p_base + 15]
            p_base += 12

        if odd_e is not None:
            t_o = max(ptr_ready[5], acc_last_write[0] + 1)
            for k in range(6):
                t_o = max(t_o, acc_last_write[k] + 2 - 1)
                while not can_put(t_o, "ls1") or not can_put(t_o + 1, "vb"):
                    t_o += 1
                put(t_o, "ls1", ca.enc_vlddw(5, "vi1", mode="s0", unit=1))
                put(t_o + 1, "vb", ca.enc_vb_alu("vxor", f"vi{6 + k}", "vi1", f"vi{6 + k}"))
                acc_last_write[k] = t_o + 1
                t_o += 1
            ptr_last_use[5] = t_o - 1

        for rdy_t, vo_dst, src_vi in pending_va:
            t_va = max(rdy_t, va_free_t[vo_dst])
            while not can_put(t_va, "va"):
                t_va += 1
            put(t_va, "va", ca.enc_va_add16(vo_dst, src_vi, vo_dst, minus=False))
            va_free_t[vo_dst] = t_va + 5
        if n == 0:
            schedule_bases(max(0, 4 - len(r0_inits)))
        cur_t = max(e0_ts[5] + 1, acc_last_write[0] + 2)

    tf_ts = []
    t_f = acc_last_write[0] + 2
    for k in range(6):
        t_f = max(t_f, acc_last_write[k] + 2)
        while not can_put(t_f, "vb"):
            t_f += 1
        put(t_f, "vb", ca.enc_vb_vshiftw(f"vi{6 + k}", 2, f"vi{k}", logical=True))
        tf_ts.append(t_f)
        t_f += 1
    t_fa0 = max(tf_ts[0] + 3, va_free_t["vo0"])
    while not can_put(t_fa0, "va"):
        t_fa0 += 1
    put(t_fa0, "va", ca.enc_va_add16("vo0", "vi0", "vo0", minus=False))
    t_fa1 = max(tf_ts[1] + 3, va_free_t["vo1"])
    while not can_put(t_fa1, "va"):
        t_fa1 += 1
    put(t_fa1, "va", ca.enc_va_add16("vo1", "vi1", "vo1", minus=False))
    # Final 6-way vector sum folded directly into the timeline:
    t_v23 = max(tf_ts[2] + 3, tf_ts[3] + 3)
    while not can_put(t_v23, "vb"):
        t_v23 += 1
    put(t_v23, "vb", ca.enc_vb_alu("vadd16", "vi2", "vi3", "vi2"))
    t_v45 = max(tf_ts[4] + 3, tf_ts[5] + 3)
    while not can_put(t_v45, "vb"):
        t_v45 += 1
    put(t_v45, "vb", ca.enc_vb_alu("vadd16", "vi4", "vi5", "vi4"))
    t_v01 = max(t_fa0 + 5, t_fa1 + 5)
    while not can_put(t_v01, "vb"):
        t_v01 += 1
    put(t_v01, "vb", ca.enc_vb_alu("vadd16", "vo0", "vo1", "vi0"))
    t_v24 = max(t_v23 + 3, t_v45 + 3)
    while not can_put(t_v24, "vb"):
        t_v24 += 1
    put(t_v24, "vb", ca.enc_vb_alu("vadd16", "vi2", "vi4", "vi2"))
    # Set r1 = p.sums in an empty slot before the final store, and r2 = r1 via SC
    t_r1 = next((t for t in range(tf_ts[5] + 1, t_v24 + 3) if t < len(pkts) and not pkts[t]), None)
    if t_r1 is None:
        t_r1 = t_v24 + 1
        ensure(t_r1)
    pkts[t_r1]["solo"] = ca.enc_mov32_r(p.sums, 1)
    t_r2 = t_r1 + 3
    while not can_put(t_r2, "sc"):
        t_r2 += 1
    put(t_r2, "sc", ca.enc_mov_r_r(2, 1))
    t_vfin = max(t_v01 + 3, t_v24 + 3)
    while not can_put(t_vfin, "vb"):
        t_vfin += 1
    put(t_vfin, "vb", ca.enc_vb_alu("vadd16", "vi0", "vi2", "vi0"))
    t_st = max(t_vfin + 1, t_r1 + 3, t_r2 + 2)
    while not can_put(t_st, "ls0"):
        t_st += 1
    put(t_st, "ls0", ca.enc_vstdw("vi0", 1))

    order_keys = ("va", "vb", "vm", "m0", "m1", "sc", "ls0", "ls1")
    for pkt in pkts:
        if not pkt:
            a.nop(1)
        elif "solo" in pkt:
            a.emit(pkt["solo"])
        else:
            ops = [pkt[k] for k in order_keys if k in pkt]
            if len(ops) >= 2 and (ops[-1][0] & 0xBFFF) == 0xB699:
                ops.insert(0, ops.pop())
            a.pkt(*ops)

    # 16 words at p.sums: 8 ld2dw pairs + parallel M0||M1 tree reduction (26 pkts to final add!)
    for dst in range(0, 10, 2):
        a.ld2dw(2, dst, mode="inc", unit=0)                                                               # t=0..4: a0..a9
    a.pkt(ca.enc_add(0, 1, 0, unit=0), ca.enc_ld2dw(2, 10, mode="inc", unit=0))                           # t=5: a0+=a1 (rdy 10), ld a10..11
    a.pkt(ca.enc_add(2, 3, 2, unit=0), ca.enc_ld2dw(2, 12, mode="inc", unit=0))                           # t=6: a2+=a3 (rdy 11), ld a12..13
    a.pkt(ca.enc_add(4, 5, 4, unit=0), ca.enc_ld2dw(2, 14, mode="inc", unit=0))                           # t=7: a4+=a5 (rdy 12), ld a14..15
    a.add(6, 7, 6)                                                                                        # t=8: a6+=a7 (rdy 13)
    a.add(8, 9, 8)                                                                                        # t=9: a8+=a9 (rdy 14)
    a.add(10, 11, 10)                                                                                     # t=10: a10+=a11 (rdy 15)
    a.pkt(ca.enc_add(0, 2, 0, unit=0), ca.enc_add(12, 13, 12, unit=1))                                    # t=11: a0(rdy 16), a12(rdy 16)
    a.add(14, 15, 14)                                                                                     # t=12: a14(rdy 17)
    a.add(4, 6, 4)                                                                                        # t=13: a4(rdy 18)
    a.nop(1)                                                                                              # t=14
    a.add(8, 10, 8)                                                                                       # t=15: a8(rdy 20)
    a.add(0, 12, 0)                                                                                       # t=16: a0(rdy 21)
    a.nop(1)                                                                                              # t=17
    a.add(4, 14, 4)                                                                                       # t=18: a4(rdy 23)
    a.nop(2)                                                                                              # t=19..20
    a.add(0, 8, 0)                                                                                        # t=21: a0(rdy 26)
    a.nop(4)                                                                                              # t=22..25
    a.add(0, 4, 0)                                                                                        # t=26: a0(rdy 31)
    a.nop(4)
    a.ret()
    a.nop(2)


def _order_pkt(ops: list[list[int]]) -> list[list[int]]:
    has_st_tail = any(len(w) == 3 and (w[0] & 0xBFF8) == 0x87C0 for w in ops)

    def rank(w: list[int]) -> int:
        op0 = w[0] & 0xBFFF
        if op0 == 0xB699:
            return 1 if has_st_tail else 0
        if (op0 & 0xFFF8) == 0x87C0:
            return 0 if has_st_tail else 1
        if op0 in (0xAF82, 0xAFA9):
            return 2
        if (op0 & 0xFF00) == 0xBF00:
            return 3
        if (op0 & 0xBFF8) in (0x8760, 0xA760):
            return 5
        return 4

    return sorted(ops, key=rank)


def _check_and_emit(
    a: ca.CevaAsm,
    name: str,
    pkts: list[list[list[int]]],
    end_label: str | None = None,
    end_at: int | None = None,
) -> None:
    for idx, ops in enumerate(pkts):
        if end_label is not None and idx == end_at:
            a.label(end_label)
        if ops:
            ordered = _order_pkt(ops)
            b = ca.bundle_vliw(ordered, 0)
            raw_hw = sum(map(len, ordered))
            assert raw_hw <= 8, (
                f"{name}[{idx}]: raw_hw={raw_hw} > 8 (bundled={len(b)}): "
                + " || ".join(ca.decode_one(w, 0, 0)[0] for w in ordered)
            )
            a.pkt(*ordered)
        else:
            a.nop(1)


def _merge_schedule(
    base: list[list[list[int]]],
    extra: dict[int, list[list[int]]],
    min_len: int = 0,
) -> list[list[list[int]]]:
    n = max(len(base), min_len, (max(extra) + 1) if extra else 0)
    out = [list(base[i]) if i < len(base) else [] for i in range(n)]
    for t, ops in extra.items():
        out[t].extend(ops)
    return out


def _place_at(
    dst: dict[int, list[list[int]]],
    offset: int,
    seq: list[list[list[int]]],
) -> None:
    for i, ops in enumerate(seq):
        if ops:
            dst.setdefault(offset + i, []).extend(ops)


def _build_2stage_loop(vec_ops, scalar_ops, ii: int, t0: int):
    lead = [[] for _ in range(ii)]
    body = [[] for _ in range(ii)]
    drain = [[] for _ in range(ii)]
    for t, op in vec_ops:
        slot = (t - t0) % ii
        if t < t0 + ii:
            lead[slot].append(op)
            body[slot].append(op)
        else:
            body[slot].append(op)
            drain[slot].append(op)
    for slot, modes, op in scalar_ops:
        if "lead" in modes:
            lead[slot].append(op)
        if "body" in modes:
            body[slot].append(op)
        if "drain" in modes:
            drain[slot].append(op)
    return lead, body, drain


def _make_in_pass2_loop():
    """II=14 (3.50 pkts/edge-vec, 100% VB saturation), <= 8w every packet, 0% vals||said bank conflicts."""
    ii, t0 = 14, -14
    vec_ops = [
        (-14, ca.enc_vlddw(1, "vi10", mode="s0", unit=1)),
        (-13, ca.enc_vlddw(0, "vi8", mode="s0", unit=1)),
        (-11, ca.enc_vlddw(1, "vi11", mode="s0", unit=1)),
        (-10, ca.enc_va_add16("vi8", "vi10", "vo2", minus=True)),
        (-10, ca.enc_vlddw(3, "vi9", mode="s0", unit=1)),
        (-9,  ca.enc_vstdw("vo2", 5, mode="s0")),
        (-8,  ca.enc_va_add16("vi9", "vi11", "vo3", minus=True)),
        (-7,  ca.enc_vstdw("vo3", 5, mode="s0")),
        (-7,  ca.enc_vlddw(1, "vi10", mode="s0", unit=1)),
        (-6,  ca.enc_vlddw(0, "vi8", mode="s0", unit=1)),
        (-5,  ca.enc_va_vabs16("vo2", "vi6")),
        (-4,  ca.enc_vstdw("vi6", 2, mode="s0")),
        (-4,  ca.enc_vlddw(1, "vi11", mode="s0", unit=1)),
        (-3,  ca.enc_vm_vxor("vo2", "vo3", "vi0")),
        (-3,  ca.enc_va_add16("vi8", "vi10", "vo2", minus=True)),
        (-3,  ca.enc_vlddw(3, "vi9", mode="s0", unit=1)),
        (-2,  ca.enc_vstdw("vo2", 5, mode="s0")),
        (-2,  ca.enc_va_vabs16("vo3", "vi5")),
        (-1,  ca.enc_vstdw("vi5", 2, mode="s0")),
        (-1,  ca.enc_va_add16("vi9", "vi11", "vo3", minus=True)),
        (0,   ca.enc_vstdw("vo3", 5, mode="s0")),
        (0,   ca.enc_vb_minmax("vmax16", "vi6", "vi1", "vi7")),
        (1,   ca.enc_vb_minmax("vmin16", "vi6", "vi1", "vi1")),
        (2,   ca.enc_va_vabs16("vo2", "vi6")),
        (2,   ca.enc_vb_minmax("vmin16", "vi7", "vi2", "vi2")),
        (3,   ca.enc_vstdw("vi6", 2, mode="s0")),
        (3,   ca.enc_vb_alu("vxor", "vo0", "vi0", "vo0")),
        (4,   ca.enc_vm_vxor("vo2", "vo3", "vi0")),
        (4,   ca.enc_vb_minmax("vmax16", "vi5", "vi1", "vi7")),
        (5,   ca.enc_va_vabs16("vo3", "vi5")),
        (5,   ca.enc_vb_minmax("vmin16", "vi5", "vi1", "vi1")),
        (6,   ca.enc_vstdw("vi5", 2, mode="s0")),
        (6,   ca.enc_vb_minmax("vmin16", "vi7", "vi2", "vi2")),
        (7,   ca.enc_vb_minmax("vmax16", "vi6", "vi3", "vi7")),
        (8,   ca.enc_vb_minmax("vmin16", "vi6", "vi3", "vi3")),
        (9,   ca.enc_vb_minmax("vmin16", "vi7", "vi4", "vi4")),
        (10,  ca.enc_vb_alu("vxor", "vo1", "vi0", "vo1")),
        (11,  ca.enc_vb_minmax("vmax16", "vi5", "vi3", "vi7")),
        (12,  ca.enc_vb_minmax("vmin16", "vi5", "vi3", "vi3")),
        (13,  ca.enc_vb_minmax("vmin16", "vi7", "vi4", "vi4")),
    ]
    scalar_ops = [
        (1, {"lead", "body"}, ca.enc_add(A_W0, A_VOFF, A_A0)),
        (1, {"body"},         ca.enc_mov_a_to_sc(A_A1, "r3")),
        (2, {"lead", "body"}, ca.enc_ldw(6, A_W1, post_inc=True, unit=0)),
        (8, {"lead", "body"}, ca.enc_add(A_W1, A_VOFF, A_A1)),
        (9, {"lead", "body"}, ca.enc_ldw(6, A_W0, post_inc=True, unit=0)),
        (9, {"lead", "body"}, ca.enc_mov_a_to_sc(A_A0, "r0")),
    ]
    return _build_2stage_loop(vec_ops, scalar_ops, ii, t0)


def _make_in_pass1_loop():
    """II=14 (3.50 pkts/edge-vec, 100% VB saturation), ZERO LS1 ops (100% single-port DMEM!), skips said."""
    ii, t0 = 14, -14
    vec_ops = [
        (-6, ca.enc_vlddw(0, "vo2", mode="s0", unit=0)),
        (-5, ca.enc_va_vabs16("vo2", "vi6")),
        (-5, ca.enc_vlddw(3, "vo3", mode="s0", unit=0)),
        (-4, ca.enc_vstdw("vo2", 5, mode="s0")),
        (-3, ca.enc_vm_vxor("vo2", "vo3", "vi0")),
        (-2, ca.enc_vstdw("vo3", 5, mode="s0")),
        (-2, ca.enc_va_vabs16("vo3", "vi5")),
        (-1, ca.enc_vlddw(0, "vo2", mode="s0", unit=0)),
        (0,  ca.enc_vstdw("vi6", 2, mode="s0")),
        (0,  ca.enc_vb_minmax("vmax16", "vi6", "vi1", "vi7")),
        (1,  ca.enc_vstdw("vi5", 2, mode="s0")),
        (1,  ca.enc_va_vabs16("vo2", "vi6")),
        (1,  ca.enc_vb_minmax("vmin16", "vi6", "vi1", "vi1")),
        (2,  ca.enc_vstdw("vo2", 5, mode="s0")),
        (2,  ca.enc_vb_minmax("vmin16", "vi7", "vi2", "vi2")),
        (3,  ca.enc_vb_alu("vxor", "vo0", "vi0", "vo0")),
        (3,  ca.enc_vlddw(3, "vo3", mode="s0", unit=0)),
        (4,  ca.enc_vm_vxor("vo2", "vo3", "vi0")),
        (4,  ca.enc_vb_minmax("vmax16", "vi5", "vi1", "vi7")),
        (5,  ca.enc_vstdw("vo3", 5, mode="s0")),
        (5,  ca.enc_va_vabs16("vo3", "vi5")),
        (5,  ca.enc_vb_minmax("vmin16", "vi5", "vi1", "vi1")),
        (6,  ca.enc_vstdw("vi6", 2, mode="s0")),
        (6,  ca.enc_vb_minmax("vmin16", "vi7", "vi2", "vi2")),
        (7,  ca.enc_vstdw("vi5", 2, mode="s0")),
        (7,  ca.enc_vb_minmax("vmax16", "vi6", "vi3", "vi7")),
        (8,  ca.enc_vb_minmax("vmin16", "vi6", "vi3", "vi3")),
        (9,  ca.enc_vb_minmax("vmin16", "vi7", "vi4", "vi4")),
        (10, ca.enc_vb_alu("vxor", "vo1", "vi0", "vo1")),
        (11, ca.enc_vb_minmax("vmax16", "vi5", "vi3", "vi7")),
        (12, ca.enc_vb_minmax("vmin16", "vi5", "vi3", "vi3")),
        (13, ca.enc_vb_minmax("vmin16", "vi7", "vi4", "vi4")),
    ]
    scalar_ops = [
        (2,  {"body"},         ca.enc_add(A_W1, A_VOFF, A_A1)),
        (3,  {"body"},         ca.enc_mov_a_to_sc(A_A0, "r0")),
        (4,  {"body"},         ca.enc_ldw(6, A_W0, post_inc=True, unit=0)),
        (6,  {"body"},         ca.enc_mov_a_to_sc(A_A1, "r3")),
        (7,  {"lead"},         ca.enc_ldw(6, A_W1, post_inc=True, unit=0)),
        (9,  {"lead", "body"}, ca.enc_add(A_W0, A_VOFF, A_A0)),
        (11, {"body"},         ca.enc_ldw(6, A_W1, post_inc=True, unit=0)),
    ]
    lead, body, drain = _build_2stage_loop(vec_ops, scalar_ops, ii, t0)
    return lead[7:], body, drain


def _make_out_loop():
    """II=16 (4.00 pkts/edge-vec, 4-cycle symmetry), <= 8w every packet, vi4 dedicated to VA->vstdw (100% WAW-safe)."""
    ii, t0 = 16, 0
    vec_ops = [
        (2,  ca.enc_vlddw(2, "vi8", mode="s0", unit=1)),
        (3,  ca.enc_va_add16("vo0", "vi8", "vi6", minus=True)),
        (4,  ca.enc_vlddw(5, "vi8", mode="s0", unit=1)),
        (5,  ca.enc_vb_alu("vxor", "vi8", "vi3", "vi9")),
        (7,  ca.enc_vb_vshiftw("vi9", 0, "vo3")),
        (8,  ca.enc_vb_minmax("vmax16", "vi6", "vi1", "vi6")),
        (10, ca.enc_vb_alu("vxor", "vo3", "vi6", "vi0")),
        (11, ca.enc_vstdw("vi0", 1, mode="s0")),
        (13, ca.enc_va_add16("vi8", "vi0", "vi4")),
        (14, ca.enc_vstdw("vi4", 0, mode="s0")),
        (16, ca.enc_vstdw("vi4", 4, mode="s0")),
        (6,  ca.enc_vlddw(2, "vi10", mode="s0", unit=1)),
        (7,  ca.enc_va_add16("vo0", "vi10", "vi7", minus=True)),
        (8,  ca.enc_vlddw(5, "vi9", mode="s0", unit=1)),
        (9,  ca.enc_vb_alu("vxor", "vi9", "vi3", "vi10")),
        (11, ca.enc_vb_vshiftw("vi10", 0, "vo3")),
        (12, ca.enc_vb_minmax("vmax16", "vi7", "vi1", "vi7")),
        (14, ca.enc_vb_alu("vxor", "vo3", "vi7", "vi0")),
        (15, ca.enc_vstdw("vi0", 1, mode="s0")),
        (17, ca.enc_va_add16("vi9", "vi0", "vi4")),
        (18, ca.enc_vstdw("vi4", 3, mode="s0")),
        (20, ca.enc_vstdw("vi4", 7, mode="s0")),
        (10, ca.enc_vlddw(2, "vi11", mode="s0", unit=1)),
        (11, ca.enc_va_add16("vo1", "vi11", "vi6", minus=True)),
        (12, ca.enc_vlddw(5, "vi10", mode="s0", unit=1)),
        (13, ca.enc_vb_alu("vxor", "vi10", "vi5", "vi8")),
        (15, ca.enc_vb_vshiftw("vi8", 0, "vo3")),
        (16, ca.enc_vb_minmax("vmax16", "vi6", "vi2", "vi6")),
        (18, ca.enc_vb_alu("vxor", "vo3", "vi6", "vi0")),
        (19, ca.enc_vstdw("vi0", 1, mode="s0")),
        (21, ca.enc_va_add16("vi10", "vi0", "vi4")),
        (22, ca.enc_vstdw("vi4", 0, mode="s0")),
        (24, ca.enc_vstdw("vi4", 4, mode="s0")),
        (14, ca.enc_vlddw(2, "vi11", mode="s0", unit=1)),
        (15, ca.enc_va_add16("vo1", "vi11", "vi7", minus=True)),
        (16, ca.enc_vlddw(5, "vi11", mode="s0", unit=1)),
        (17, ca.enc_vb_alu("vxor", "vi11", "vi5", "vi9")),
        (19, ca.enc_vb_vshiftw("vi9", 0, "vo3")),
        (20, ca.enc_vb_minmax("vmax16", "vi7", "vi2", "vi7")),
        (22, ca.enc_vb_alu("vxor", "vo3", "vi7", "vi0")),
        (23, ca.enc_vstdw("vi0", 1, mode="s0")),
        (25, ca.enc_va_add16("vi11", "vi0", "vi4")),
        (26, ca.enc_vstdw("vi4", 3, mode="s0")),
        (28, ca.enc_vstdw("vi4", 7, mode="s0")),
    ]
    scalar_ops = [
        (1,  {"lead", "body"}, ca.enc_ldw(6, A_W0, post_inc=True, unit=0)),
        (1,  {"body"},         ca.enc_add(A_W1, A_VOFF, A_A1)),
        (5,  {"body"},         ca.enc_add(A_W1, A_VOFF_HI, A_B1)),
        (7,  {"body"},         ca.enc_mov_a_to_sc(A_A0, "r0")),
        (9,  {"lead", "body"}, ca.enc_ldw(6, A_W1, post_inc=True, unit=0)),
        (9,  {"lead", "body"}, ca.enc_add(A_W0, A_VOFF, A_A0)),
        (11, {"body"},         ca.enc_mov_a_to_sc(A_B0, "r4")),
        (13, {"lead", "body"}, ca.enc_add(A_W0, A_VOFF_HI, A_B0)),
        (13, {"body"},         ca.enc_mov_a_to_sc(A_A1, "r3")),
        (15, {"body"},         ca.enc_mov_a_to_sc(A_B1, "r7")),
    ]
    lead, body, drain = _build_2stage_loop(vec_ops, scalar_ops, ii, t0)
    return lead[1:], body, drain[:13]


def _add_mid_store(dm: dict[int, list[list[int]]], st_vo0_t: int = 24) -> None:
    """13-pkt mid_store (t=14..26) after in_drain[13], respecting vshiftw -> VA lat >= 3."""
    def pd(t, op):
        dm.setdefault(t, []).append(op)

    pd(14, ca.enc_vstdw("vo0", 4, mode="s0"))
    pd(14, ca.enc_vb_vshiftw("vi1", 1, "vi6"))
    pd(15, ca.enc_vstdw("vo1", 4, mode="s0"))
    pd(15, ca.enc_vb_vshiftw("vi2", 1, "vi7"))
    pd(16, ca.enc_vb_vshiftw("vi3", 1, "vi8"))
    pd(17, ca.enc_vb_vshiftw("vi4", 1, "vi9"))
    pd(17, ca.enc_va_add16("vi1", "vi6", "vi10", minus=True))
    pd(18, ca.enc_vstdw("vi10", 4, mode="s0"))
    pd(18, ca.enc_va_add16("vi2", "vi7", "vi7", minus=True))
    pd(19, ca.enc_va_add16("vi3", "vi8", "vi11", minus=True))
    pd(20, ca.enc_vstdw("vi11", 4, mode="s0"))
    pd(20, ca.enc_va_add16("vi4", "vi9", "vi4", minus=True))
    pd(23, ca.enc_va_add16("vi7", "vi1", "vo0"))
    pd(st_vo0_t, ca.enc_vstdw("vo0", 4, mode="s0"))
    pd(25, ca.enc_va_add16("vi4", "vi3", "vo1"))
    pd(26, ca.enc_vstdw("vo1", 4, mode="s0"))


def _emit_in_vp2_epilogue(a: ca.CevaAsm, pass1: bool) -> None:
    """Restore r6 -> write_0 from g2(10) and prepare Phase-B regs after vp==2 (7 pkts, 0 F8xx VLIW conflicts)."""
    a.emit(ca.enc_mov_r_r(6, 10))
    a.emit(ca.enc_mov_a_to_sc(A_VALSA, "r2"))
    a.emit(ca.enc_mov_a_to_sc(A_VALSQ, "r5"))
    a.emit(ca.enc_vlddw(6, "vi8", mode="s1" if pass1 else "s2", unit=0))
    a.mov32_d(COL // 2, A_VOFF_HI)
    a.pkt(ca.enc_sub(A_VOFF, A_VOFF, A_VOFF), ca.enc_mov_r_r(8, 6))
    a.emit(ca.enc_mov_r_r(1, 9))


def _emit_in_even_loop(a: ca.CevaAsm, tag: str, pass1: bool, lead, body, drain) -> None:
    """1-copy vp=0..2 Phase-A loop for even degrees (compact ~650 B, overlaps CAP/vclr into lead)."""
    init0: dict[int, list[list[int]]] = {}

    def p0(t, op):
        init0.setdefault(t, []).append(op)

    p0(0,  ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
    p0(0,  ca.enc_vlddw(7, "vi1", mode="none", unit=1))
    p0(0,  ca.enc_vb_vclr("vo0"))
    p0(1,  ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
    p0(1,  ca.enc_vlddw(7, "vi2", mode="none", unit=1))
    p0(1,  ca.enc_vb_vclr("vo1"))
    p0(2,  ca.enc_ldw(6, A_B0, post_inc=True, unit=0))
    p0(2,  ca.enc_vlddw(7, "vi3", mode="none", unit=1))
    p0(3,  ca.enc_vlddw(7, "vi4", mode="none", unit=1))
    p0(3,  ca.enc_sq_mov_lci0(A_LOOP_N))
    p0(5,  ca.enc_mov_a_to_sc(A_W0, "r0"))
    p0(6,  ca.enc_mov_a_to_sc(A_W1, "r3"))
    p0(7,  ca.enc_mov_a_to_a(A_W0, A_B0))
    if pass1:
        p0(7,  ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
        p0(8,  ca.enc_vlddw(0, "vo2", mode="s0", unit=0))
        p0(9,  ca.enc_va_vabs16("vo2", "vi6"))
        p0(9,  ca.enc_vlddw(3, "vo3", mode="s0", unit=0))
        p0(10, ca.enc_vstdw("vo2", 5, mode="s0"))
        p0(11, ca.enc_vm_vxor("vo2", "vo3", "vi0"))
        p0(12, ca.enc_vstdw("vo3", 5, mode="s0"))
        p0(12, ca.enc_va_vabs16("vo3", "vi5"))
        p0(12, ca.enc_add(A_W0, A_VOFF, A_A0))
        p0(13, ca.enc_vlddw(0, "vo2", mode="s0", unit=0))
        _check_and_emit(a, f"{tag}_init0_lead", [init0.get(t, []) for t in range(14)])
    else:
        _check_and_emit(a, f"{tag}_init0", [init0.get(t, []) for t in range(11)])
        _check_and_emit(a, f"{tag}_vp0_lead", lead)

    a.label(f"{tag}_vp")
    a.bkrep(f"{tag}_end")
    _check_and_emit(a, f"{tag}_body", body, end_label=f"{tag}_end", end_at=len(body) - 3)
    dm: dict[int, list[list[int]]] = {}

    def pd(t, op):
        dm.setdefault(t, []).append(op)

    pd(3 if pass1 else 1, ca.enc_mov_r_r(10, 6))             # g2 = write_0 + 8/12 (no 3w vstdw!)
    pd(0 if pass1 else 1, ca.enc_add_imm(A_VOFF, 128, A_VOFF))  # 128, 256, 384
    pd(4 if pass1 else 2, ca.enc_mov_r_r(6, 8))              # r6 = read_0 (ready @ 7 <= pd(8) ldw)
    pd(6,  ca.enc_sub(A_MID_STEP, A_VOFF, A_TMP))            # 256, 128, 0 (ready @ 11)
    pd(8,  ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
    pd(9,  ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
    pd(10, ca.enc_ldw(6, A_B0, post_inc=True, unit=0))
    pd(13, ca.enc_add(A_W0, A_VOFF, A_A0))
    pd(14, ca.enc_add(A_W1, A_VOFF, A_A1))
    pd(15, ca.enc_sq_mov_lci0(A_LOOP_N))
    pd(16, ca.enc_mov_a_to_a(A_W0, A_B0))
    pd(17, ca.enc_mov_a_to_sc(A_A0, "r0"))
    pd(19, ca.enc_mov_a_to_sc(A_A1, "r3"))
    if pass1:
        pd(19, ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
    _add_mid_store(dm, st_vo0_t=24)
    pd(21, ca.enc_cmp_eq_zero(A_TMP, pr=0))                  # pr0 = (vp == 2), standalone 0x8DC6 (dist=6)
    pd(22, ca.enc_vlddw(7, "vi2", mode="none", unit=1))
    pd(24, ca.enc_vlddw(7, "vi1", mode="none", unit=1))
    pd(26, ca.enc_vlddw(7, "vi3", mode="none", unit=1))
    pd(26, ca.enc_vb_vclr("vo0"))
    _check_and_emit(a, f"{tag}_drain_mid", _merge_schedule(drain, dm, min_len=27))

    a.br(f"{tag}_vp2_done", cc="pr0")
    a.nop(2)
    # vp = 0, 1: overlap CAP->vi4 & vclr vo1 onto `lead`, then branch back to `bkrep`!
    ld_ex: dict[int, list[list[int]]] = {}
    if pass1:
        ld_ex[0] = [ca.enc_vlddw(7, "vi4", mode="none", unit=1)]
        ld_ex[1] = [ca.enc_vb_vclr("vo1")]
        _check_and_emit(a, f"{tag}_next_lead", _merge_schedule(lead[1:], ld_ex))
    else:
        ld_ex[2] = [ca.enc_vlddw(7, "vi4", mode="none", unit=1)]
        ld_ex[5] = [ca.enc_vb_vclr("vo1")]
        _check_and_emit(a, f"{tag}_next_lead", _merge_schedule(lead, ld_ex))
    a.br(f"{tag}_vp")
    a.nop(2)

    a.label(f"{tag}_vp2_done")
    _emit_in_vp2_epilogue(a, pass1)


def _emit_in_odd_loop(a: ca.CevaAsm, tag: str, pass1: bool, lead, body, drain) -> None:
    """1-copy vp=0..2 Phase-A loop for odd degrees (compact ~720 B, 1-edge peel overlapped into lead)."""
    init0: dict[int, list[list[int]]] = {}

    def p0(t, op):
        init0.setdefault(t, []).append(op)

    p0(0, ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
    p0(0, ca.enc_vlddw(7, "vi2", mode="none", unit=1))
    p0(1, ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
    p0(1, ca.enc_vlddw(7, "vi4", mode="none", unit=1))
    p0(2, ca.enc_ldw(6, A_B0, post_inc=True, unit=0))
    p0(3, ca.enc_ldw(6, A_B1, post_inc=True, unit=0))
    p0(4, ca.enc_sq_mov_lci0(A_LOOP_N))
    p0(5, ca.enc_mov_a_to_sc(A_W0, "r0"))
    p0(6, ca.enc_mov_a_to_a(A_A0, A_W1))
    p0(7, ca.enc_mov_a_to_a(A_A1, A_B0))
    p0(8, ca.enc_mov_a_to_a(A_W0, A_B1))
    _check_and_emit(a, f"{tag}_init0", [init0.get(t, []) for t in range(9)])

    a.label(f"{tag}_vp")
    peel: dict[int, list[list[int]]] = {}

    def pp(t, op):
        peel.setdefault(t, []).append(op)

    if pass1:
        pp(0, ca.enc_vlddw(0, "vo0", mode="s0", unit=0))
        pp(1, ca.enc_vlddw(0, "vo1", mode="s0", unit=0))
        pp(1, ca.enc_va_vabs16("vo0", "vi6"))
        pp(2, ca.enc_va_vabs16("vo1", "vi5"))
        pp(2, ca.enc_vstdw("vo0", 5, mode="s0"))
        pp(3, ca.enc_vstdw("vo1", 5, mode="s0"))
        pp(3, ca.enc_mov_a_to_sc(A_A0, "r0"))
        pp(4, ca.enc_mov_a_to_sc(A_A1, "r3"))
        pp(4, ca.enc_vstdw("vi6", 2, mode="s0"))
        pp(5, ca.enc_vstdw("vi5", 2, mode="s0"))
        pp(6, ca.enc_vb_minmax("vmin16", "vi6", "vi2", "vi1"))
        pp(7, ca.enc_vb_minmax("vmin16", "vi5", "vi4", "vi3"))
        _place_at(peel, 6, lead)
        peel_len = 6 + len(lead)
    else:
        pp(0,  ca.enc_vlddw(0, "vi8", mode="s0", unit=1))
        pp(1,  ca.enc_vlddw(1, "vi10", mode="s0", unit=1))
        pp(2,  ca.enc_vlddw(0, "vi9", mode="s0", unit=1))
        pp(2,  ca.enc_va_add16("vi8", "vi10", "vo0", minus=True))
        pp(3,  ca.enc_vlddw(1, "vi11", mode="s0", unit=1))
        pp(3,  ca.enc_vstdw("vo0", 5, mode="s0"))
        pp(3,  ca.enc_mov_a_to_sc(A_A0, "r0"))
        pp(4,  ca.enc_va_add16("vi9", "vi11", "vo1", minus=True))
        pp(4,  ca.enc_mov_a_to_sc(A_A1, "r3"))
        pp(5,  ca.enc_vstdw("vo1", 5, mode="s0"))
        pp(7,  ca.enc_va_vabs16("vo0", "vi6"))
        pp(8,  ca.enc_vstdw("vi6", 2, mode="s0"))
        pp(9,  ca.enc_va_vabs16("vo1", "vi5"))
        pp(10, ca.enc_vstdw("vi5", 2, mode="s0"))
        pp(12, ca.enc_vb_minmax("vmin16", "vi6", "vi2", "vi1"))
        pp(14, ca.enc_vb_minmax("vmin16", "vi5", "vi4", "vi3"))
        _place_at(peel, 11, lead)
        peel_len = 11 + len(lead)

    _check_and_emit(a, f"{tag}_peel_lead", [peel.get(t, []) for t in range(peel_len)])
    a.bkrep(f"{tag}_end")
    _check_and_emit(a, f"{tag}_body", body, end_label=f"{tag}_end", end_at=len(body) - 3)
    dm: dict[int, list[list[int]]] = {}

    def pd(t, op):
        dm.setdefault(t, []).append(op)

    pd(3 if pass1 else 1, ca.enc_mov_r_r(10, 6))             # g2 = write_0 + 8/12 (no 3w vstdw!)
    pd(0 if pass1 else 1, ca.enc_add_imm(A_VOFF, 128, A_VOFF))  # 128, 256, 384
    pd(4 if pass1 else 2, ca.enc_mov_r_r(6, 8))              # r6 = read_0 (ready @ 7 <= pd(8) ldw)
    pd(6,  ca.enc_sub(A_MID_STEP, A_VOFF, A_VOFF_HI))        # 256, 128, 0 (ready @ 11; Phase A doesn't use A_VOFF_HI)
    pd(8,  ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
    pd(9,  ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
    pd(10, ca.enc_ldw(6, A_B0, post_inc=True, unit=0))
    pd(11, ca.enc_ldw(6, A_B1, post_inc=True, unit=0))
    pd(13, ca.enc_add(A_W0, A_VOFF, A_TMP))
    pd(14, ca.enc_add(A_W1, A_VOFF, A_A0))
    pd(15, ca.enc_add(A_B0, A_VOFF, A_A1))
    pd(16, ca.enc_mov_a_to_a(A_W0, A_B1))
    pd(19, ca.enc_mov_a_to_sc(A_TMP, "r0"))
    _add_mid_store(dm, st_vo0_t=24)
    pd(21, ca.enc_cmp_eq_zero(A_VOFF_HI, pr=0))              # pr0 = (vp == 2), standalone 0x8DC6 (dist=6)
    pd(22, ca.enc_vlddw(7, "vi2", mode="none", unit=1))
    pd(23, ca.enc_sq_mov_lci0(A_LOOP_N))
    pd(26, ca.enc_vlddw(7, "vi4", mode="none", unit=1))
    _check_and_emit(a, f"{tag}_drain_mid", _merge_schedule(drain, dm, min_len=27))

    a.br(f"{tag}_vp2_done", cc="pr0")
    a.nop(2)
    a.br(f"{tag}_vp")
    a.nop(2)

    a.label(f"{tag}_vp2_done")
    _emit_in_vp2_epilogue(a, pass1)


def _make_out_odd_peel(lead):
    """1-edge odd peel fused with `out_lead` starting at t=17."""
    op_p: dict[int, list[list[int]]] = {}

    def po(t, op):
        op_p.setdefault(t, []).append(op)

    po(0,  ca.enc_vlddw(2, "vi8", mode="s0", unit=1))
    po(0,  ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
    po(1,  ca.enc_vlddw(5, "vi9", mode="s0", unit=1))
    po(1,  ca.enc_va_add16("vo0", "vi8", "vi6", minus=True))
    po(2,  ca.enc_vlddw(2, "vi10", mode="s0", unit=1))
    po(2,  ca.enc_vb_alu("vxor", "vi9", "vi3", "vi8"))
    po(3,  ca.enc_vlddw(5, "vi11", mode="s0", unit=1))
    po(3,  ca.enc_va_add16("vo1", "vi10", "vi7", minus=True))
    po(4,  ca.enc_vb_vshiftw("vi8", 0, "vo3"))
    po(5,  ca.enc_vb_alu("vxor", "vi11", "vi5", "vi10"))
    po(5,  ca.enc_add(A_W1, A_VOFF, A_A0))
    po(6,  ca.enc_vb_minmax("vmax16", "vi6", "vi1", "vi6"))
    po(6,  ca.enc_add(A_W1, A_VOFF_HI, A_W1))
    po(7,  ca.enc_vb_vshiftw("vi10", 0, "vo2"))
    po(8,  ca.enc_vb_alu("vxor", "vo3", "vi6", "vi0"))
    po(9,  ca.enc_vstdw("vi0", 1, mode="s0"))
    po(9,  ca.enc_vb_minmax("vmax16", "vi7", "vi2", "vi7"))
    po(11, ca.enc_va_add16("vi9", "vi0", "vi4"))
    po(11, ca.enc_vb_alu("vxor", "vo2", "vi7", "vi0"))
    po(12, ca.enc_vstdw("vi4", 0, mode="s0"))
    po(13, ca.enc_vstdw("vi4", 4, mode="s0"))
    po(14, ca.enc_vstdw("vi0", 1, mode="s0"))
    po(14, ca.enc_va_add16("vi11", "vi0", "vi4"))
    po(15, ca.enc_vstdw("vi4", 0, mode="s0"))
    po(16, ca.enc_vstdw("vi4", 4, mode="s0"))
    po(16, ca.enc_mov_a_to_sc(A_A1, "r0"))
    po(17, ca.enc_mov_a_to_sc(A_B1, "r4"))
    po(18, ca.enc_mov_a_to_sc(A_A0, "r3"))
    po(19, ca.enc_mov_a_to_sc(A_W1, "r7"))
    _place_at(op_p, 17, lead)
    return [op_p.get(t, []) for t in range(17 + len(lead))]


def _emit_out_even_3vp(a: ca.CevaAsm, tag: str, lead, body, drain) -> None:
    """3x-unrolled fused Phase B (`out`) for even degrees (maximum speed on 67% of r34/r12 rows!)."""
    s0: dict[int, list[list[int]]] = {}

    def p0(t, op):
        s0.setdefault(t, []).append(op)

    p0(0,  ca.enc_mov_a_to_sc(A_MID_BASE, "r3"))
    p0(0,  ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
    p0(1,  ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
    p0(2,  ca.enc_sq_mov_lci0(A_LOOP_N))
    p0(3,  ca.enc_vlddw(3, "vi3", mode="s0", unit=1))
    p0(4,  ca.enc_vlddw(3, "vi5", mode="s0", unit=1))
    p0(5,  ca.enc_vlddw(3, "vi1", mode="s0", unit=1))
    p0(5,  ca.enc_add(A_W0, A_VOFF_HI, A_B0))
    p0(5,  ca.enc_mov_a_to_sc(A_W0, "r0"))
    p0(6,  ca.enc_vlddw(3, "vi2", mode="s0", unit=1))
    p0(6,  ca.enc_add(A_W1, A_VOFF_HI, A_B1))
    p0(7,  ca.enc_vlddw(3, "vo0", mode="s0", unit=0))
    p0(8,  ca.enc_vlddw(3, "vo1", mode="s0", unit=0))
    p0(9,  ca.enc_mov_a_to_sc(A_B0, "r4"))
    p0(9,  ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
    p0(10, ca.enc_mov_a_to_sc(A_W1, "r3"))
    p0(11, ca.enc_mov_a_to_sc(A_B1, "r7"))
    _place_at(s0, 8, lead[1:])
    _check_and_emit(a, f"{tag}_s0_lead", [s0.get(t, []) for t in range(8 + len(lead) - 1)])

    for vp in range(3):
        a.bkrep(f"{tag}_vp{vp}_end")
        _check_and_emit(a, f"{tag}_vp{vp}_body", body, end_label=f"{tag}_vp{vp}_end", end_at=len(body) - 3)
        dm: dict[int, list[list[int]]] = {}

        def pd(t, op):
            dm.setdefault(t, []).append(op)

        if vp < 2:
            pd(0,  ca.enc_add_imm(A_VOFF, 128, A_VOFF))
            pd(1,  ca.enc_mov_r_r(6, 8))
            pd(1,  ca.enc_add_imm(A_VOFF_HI, 128, A_VOFF_HI))
            pd(2,  ca.enc_add(A_MID_BASE if vp == 0 else A_TMP, A_MID_STEP, A_TMP))
            pd(5,  ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
            pd(7,  ca.enc_mov_a_to_sc(A_TMP, "r0"))
            pd(9,  ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
            pd(10, ca.enc_vlddw(0, "vi3", mode="s0", unit=1))
            pd(10, ca.enc_add(A_W0, A_VOFF, A_A0))
            pd(11, ca.enc_vlddw(0, "vi5", mode="s0", unit=1))
            pd(11, ca.enc_add(A_W0, A_VOFF_HI, A_B0))
            pd(12, ca.enc_vlddw(0, "vi1", mode="s0", unit=1))
            pd(12, ca.enc_sq_mov_lci0(A_LOOP_N))
            pd(13, ca.enc_vlddw(0, "vi2", mode="s0", unit=1))
            pd(14, ca.enc_vlddw(0, "vo0", mode="s0", unit=0))
            pd(14, ca.enc_add(A_W1, A_VOFF, A_A1))
            pd(15, ca.enc_vlddw(0, "vo1", mode="s0", unit=0))
            pd(15, ca.enc_add(A_W1, A_VOFF_HI, A_B1))
            pd(16, ca.enc_mov_a_to_sc(A_A0, "r0"))
            pd(16, ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
            pd(17, ca.enc_mov_a_to_sc(A_B0, "r4"))
            pd(18, ca.enc_mov_a_to_sc(A_A1, "r3"))
            pd(19, ca.enc_mov_a_to_sc(A_B1, "r7"))
            _place_at(dm, 15, lead[1:])
            merged = _merge_schedule(drain, dm, min_len=15 + len(lead) - 1)
            _check_and_emit(a, f"{tag}_vp{vp}_drain_lead", merged)
        else:
            pd(1,  ca.enc_sub_imm(A_ROWS, 1, A_ROWS))
            pd(1,  ca.enc_mov_a_to_sc(A_VALSA, "r2"))
            pd(2,  ca.enc_mov_a_to_sc(A_VALSQ, "r5"))
            pd(4,  ca.enc_sub(A_VOFF, A_VOFF, A_VOFF))
            pd(5,  ca.enc_vlddw(6, "vi8", mode="s1", unit=0))
            pd(9,  ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
            pd(10, ca.enc_mov_a_to_sc(A_MID_BASE, "r4"))
            pd(11, ca.enc_cmp_eq_zero(A_ROWS, pr=0))         # standalone 0x8DC6 (drain[11] empty; dist=4)
            pd(12, ca.enc_mov_r_r(9, 1))
            merged = _merge_schedule(drain, dm, min_len=15)
            _check_and_emit(a, f"{tag}_vp2_drain_end", merged)


def _emit_out_odd_loop(a: ca.CevaAsm, tag: str, lead, body, drain) -> None:
    """1-copy vp=0..2 Phase-B (`out`) loop for odd degrees (compact ~780 B)."""
    s0: dict[int, list[list[int]]] = {}

    def p0(t, op):
        s0.setdefault(t, []).append(op)

    p0(0, ca.enc_mov_a_to_sc(A_MID_BASE, "r3"))
    p0(0, ca.enc_ldw(6, A_W0, post_inc=True, unit=0))
    p0(1, ca.enc_ldw(6, A_W1, post_inc=True, unit=0))
    p0(2, ca.enc_sq_mov_lci0(A_LOOP_N))
    p0(2, ca.enc_mov_a_to_a(A_TMP, A_MID_BASE))              # mid_ptr = p.mid
    p0(3, ca.enc_vlddw(3, "vi3", mode="s0", unit=1))
    p0(4, ca.enc_vlddw(3, "vi5", mode="s0", unit=1))
    p0(5, ca.enc_vlddw(3, "vi1", mode="s0", unit=1))
    p0(5, ca.enc_add(A_W0, A_VOFF_HI, A_B0))
    p0(5, ca.enc_mov_a_to_sc(A_W0, "r0"))
    p0(6, ca.enc_vlddw(3, "vi2", mode="s0", unit=1))
    p0(6, ca.enc_add(A_W1, A_VOFF_HI, A_B1))
    p0(6, ca.enc_mov_a_to_a(A_A1, A_W1))
    p0(7, ca.enc_vlddw(3, "vo0", mode="s0", unit=0))
    p0(8, ca.enc_vlddw(3, "vo1", mode="s0", unit=0))
    p0(9, ca.enc_mov_a_to_sc(A_B0, "r4"))
    _check_and_emit(a, f"{tag}_s0", [s0.get(t, []) for t in range(10)])

    a.label(f"{tag}_vp")
    _check_and_emit(a, f"{tag}_odd_lead", _make_out_odd_peel(lead))
    a.bkrep(f"{tag}_end")
    _check_and_emit(a, f"{tag}_body", body, end_label=f"{tag}_end", end_at=len(body) - 3)
    dm: dict[int, list[list[int]]] = {}

    def pd(t, op):
        dm.setdefault(t, []).append(op)

    pd(0,  ca.enc_add_imm(A_VOFF, 128, A_VOFF))              # 128, 256, 384
    pd(1,  ca.enc_mov_r_r(10, 6))                            # g2 = next_row + 8
    pd(1,  ca.enc_add_imm(A_VOFF_HI, 128, A_VOFF_HI))
    pd(2,  ca.enc_add(A_TMP, A_MID_STEP, A_TMP))             # mid + (vp+1)*384
    pd(5,  ca.enc_mov_r_r(6, 8))                             # r6 = write_0 (ready @ 8)
    pd(5,  ca.enc_sub(A_MID_STEP, A_VOFF, A_A0))             # 256, 128, 0 (ready @ 10)
    pd(7,  ca.enc_mov_a_to_sc(A_TMP, "r0"))                  # r0 = mid_ptr (ready @ 10)
    pd(9,  ca.enc_ldw(6, A_W0, post_inc=True, unit=0))       # next vp write_0 (ready @ 14)
    pd(10, ca.enc_vlddw(0, "vi3", mode="s0", unit=1))
    pd(11, ca.enc_cmp_eq_zero(A_A0, pr=0))                   # pr0 = (vp == 2), standalone 0x8DC6 (dist=4)
    pd(12, ca.enc_vlddw(0, "vi5", mode="s0", unit=1))
    pd(13, ca.enc_vlddw(0, "vi1", mode="s0", unit=1))
    pd(13, ca.enc_sq_mov_lci0(A_LOOP_N))
    _check_and_emit(a, f"{tag}_drain", _merge_schedule(drain, dm, min_len=15))

    a.br(f"{tag}_vp2_done", cc="pr0")
    a.nop(2)
    # vp = 0, 1: finish 3 mid loads + write_1 + r0/r4/A_A1/A_B1 (7 pkts), then loop back!
    nx: dict[int, list[list[int]]] = {}

    def pn(t, op):
        nx.setdefault(t, []).append(op)

    pn(0, ca.enc_vlddw(0, "vi2", mode="s0", unit=1))
    pn(0, ca.enc_ldw(6, A_W1, post_inc=True, unit=0))        # next vp write_1 (ready @ 5)
    pn(0, ca.enc_add(A_W0, A_VOFF, A_A0))                    # next vp e0 llr0 (ready SC @ 4)
    pn(1, ca.enc_vlddw(0, "vo0", mode="s0", unit=0))
    pn(1, ca.enc_add(A_W0, A_VOFF_HI, A_B0))                 # next vp e0 llr1 (ready SC @ 5)
    pn(2, ca.enc_vlddw(0, "vo1", mode="s0", unit=0))
    pn(4, ca.enc_mov_a_to_sc(A_A0, "r0"))
    pn(5, ca.enc_mov_a_to_sc(A_B0, "r4"))
    pn(5, ca.enc_add(A_W1, A_VOFF, A_A1))
    pn(6, ca.enc_add(A_W1, A_VOFF_HI, A_B1))
    _check_and_emit(a, f"{tag}_next_vp", [nx.get(t, []) for t in range(7)])
    a.br(f"{tag}_vp")
    a.nop(2)

    a.label(f"{tag}_vp2_done")
    a.pkt(ca.enc_sub_imm(A_ROWS, 1, A_ROWS), ca.enc_mov_r_r(6, 10))
    a.emit(ca.enc_mov_a_to_sc(A_VALSA, "r2"))
    a.emit(ca.enc_mov_a_to_sc(A_VALSQ, "r5"))
    a.pkt(ca.enc_sub(A_VOFF, A_VOFF, A_VOFF), ca.enc_vlddw(6, "vi8", mode="s1", unit=0))
    a.pkt(ca.enc_ldw(6, A_W0, post_inc=True, unit=0), ca.enc_mov_a_to_sc(A_MID_BASE, "r4"))
    a.cmp_eq_zero(A_ROWS, pr=0)                              # standalone 0x8DC6 (dist=4 to br)
    a.emit(ca.enc_mov_r_r(9, 1))
    a.nop(2)


def emit_pass(a: ca.CevaAsm, label: str, p: Place) -> None:
    """Loop-interchanged 2-vector-pair LDPC pass exposing BOTH `f"{label}_first"` (Pass 1, skips said reads
    and zeroing) and `label` (Pass 2+). ABI: r6 = decoder table, a12 = row count, vc1 = -LESS of its code.
    Keeps least/next/sign in vector registers across edges, cutting DMEM vector traffic ~2x vs edge-major."""
    in1_lead, in1_body, in1_drain = _make_in_pass1_loop()
    in2_lead, in2_body, in2_drain = _make_in_pass2_loop()
    out_lead, out_body, out_drain = _make_out_loop()

    # Pass 1 entry (pr1 = True; does not read `p.said`)
    a.label(f"{label}_first")
    a.mov32_d(1, A_W0)
    a.nop(5)
    a.cmp_eq_imm4(A_W0, 1, pr=1)
    a.br(f"{label}_common")
    a.nop(2)

    # Pass 2+ entry (pr1 = False)
    a.label(label)
    a.mov32_d(0, A_W0)
    a.nop(5)
    a.cmp_eq_imm4(A_W0, 1, pr=1)

    a.label(f"{label}_common")
    a.mov32_d(CAP * 0x10001, 0)
    a.mov32_r(p.cap, 7)
    a.mov32_r(64, "s0")
    a.mov32_r((-8) & 0xFFFFFFFF, "s1")
    a.mov32_r((-12) & 0xFFFFFFFF, "s2")
    a.mov32_r(p.said, 1)
    a.mov32_d(p.vals_a, A_VALSA)
    a.mov32_d(p.vals_q, A_VALSQ)
    a.mov32_d(p.mid, A_MID_BASE)
    a.mov32_d(6 * 64, A_MID_STEP)
    a.mov32_d(1, A_ONE)
    a.mov32_d(0, A_VOFF)
    a.emit(ca.enc_vb_vmova_a0_vc0())
    a.nop(2)
    a.emit(ca.enc_vb_vfill(0, "vi0"))
    a.vmovi(-15, 0)
    a.nop(2)
    a.vstdw("vi0", 7, mode="none")
    a.ldw(6, A_W0, post_inc=True)
    a.emit(ca.enc_mov_a_to_sc(A_MID_BASE, "r4"))
    a.emit(ca.enc_mov_a_to_sc(A_VALSA, "r2"))
    a.emit(ca.enc_mov_a_to_sc(A_VALSQ, "r5"))
    a.emit(ca.enc_mov_r_r(9, 1))
    a.nop(1)

    a.label(f"{label}_row")
    a.pkt(ca.enc_sub_imm(A_W0, 3, A_LOOP_N), ca.enc_mov_r_r(8, 6))
    a.emit(ca.enc_and(A_ONE, A_W0))
    a.mov32_r(p.cap, 7)
    a.nop(2)
    a.shift(A_LOOP_N, -1, A_LOOP_N, logical=True)
    a.cmp_eq_imm4(A_W0, 0, pr=0)
    a.nop(1)
    a.br(f"{label}_p1", cc="pr1")
    a.nop(2)

    # Pass 2+ Phase A -> falls straight into Phase B
    a.br(f"{label}_p2_odd", cc="pr0")
    a.nop(2)
    _emit_in_even_loop(a, f"{label}_p2e", False, in2_lead, in2_body, in2_drain)
    a.label(f"{label}_out_even")
    _emit_out_even_3vp(a, f"{label}_oe", out_lead, out_body, out_drain)
    a.br(f"{label}_done", cc="pr0")
    a.nop(2)
    a.br(f"{label}_row")
    a.nop(2)

    a.label(f"{label}_p2_odd")
    _emit_in_odd_loop(a, f"{label}_p2o", False, in2_lead, in2_body, in2_drain)
    a.label(f"{label}_out_odd")
    _emit_out_odd_loop(a, f"{label}_oo", out_lead, out_body, out_drain)
    a.br(f"{label}_done", cc="pr0")
    a.nop(2)
    a.br(f"{label}_row")
    a.nop(2)

    # Pass 1 Phase A -> branches directly to Phase B
    a.label(f"{label}_p1")
    a.br(f"{label}_p1_odd", cc="pr0")
    a.nop(2)
    _emit_in_even_loop(a, f"{label}_p1e", True, in1_lead, in1_body, in1_drain)
    a.br(f"{label}_out_even")
    a.nop(2)

    a.label(f"{label}_p1_odd")
    _emit_in_odd_loop(a, f"{label}_p1o", True, in1_lead, in1_body, in1_drain)
    a.br(f"{label}_out_odd")
    a.nop(2)

    a.label(f"{label}_done")
    a.ret()
    a.nop(2)


def search(kernel, tries: int) -> tuple[int, int, int]:
    """(packets, seed, keep) of the shortest."""
    best = (1 << 30, 0, 0)
    for seed in range(tries):
        for keep in range(3, 10):
            try:
                best = min(best, (kernel(ca.CevaAsm(0x10000), seed, keep), seed, keep))
            except NoRegister:
                pass
    return best


def model(base: list[list[int]], llr: list[int], said: dict, less: int) -> list[int]:
    """A pass of the C decoder over one word, its columns not turned."""
    llr = list(llr)
    for r, row in enumerate(base):
        cols = [c for c in range(COLS) if row[c] >= 0]
        for i in range(Z):
            at = [c * Z + (i + row[c]) % Z for c in cols]
            t = [llr[x] - said.get((r, c, i), 0) for x, c in zip(at, cols)]
            size = sorted([min(abs(v), CAP) for v in t] + [CAP, CAP])           # true 2's-complement abs (VA.vabs16)
            least, nxt = size[0], size[1]
            neg = sum(v < 0 for v in t) & 1
            for x, c, v in zip(at, cols, t):
                m = nxt if abs(v) <= least else least
                m -= m >> less
                m = ~m if neg ^ (v < 0) else m
                said[r, c, i] = m
                llr[x] = v + m
                assert abs(llr[x]) < 32768
    return llr


def failing(base: list[list[int]], llr: list[int]) -> int:
    return sum(sum(llr[c * Z + (i + v) % Z] < 0 for c, v in enumerate(row) if v >= 0) & 1 for row in base for i in range(Z))


def verify() -> None:
    import ceva_sim
    import dsp_kernels as kern  # noqa: F401
    rnd = random.Random(5)
    p, table = Place(0x20000, 0x25000), 0x40000
    for rate, base in base_matrices().items():
        a = ca.CevaAsm(0x1000)
        a.vec_init(enable_stride=True, include_modg=True)
        a.sp_init_dmem()
        a.nop(3)
        a.call_label("check")
        a.nop(3)
        a.mov32_r(0x100, 0)
        a.nop(4)
        a.stw(0, 0)
        a.mov32_r(table, 6)
        a.mov32_d(len(base), A_ROWS)
        a.vmovi(-LESS[rate], 1)
        a.nop(4)
        a.label("start1")
        a.call_label("pass_first")
        a.nop(3)
        a.label("stop1")
        a.halt()
        a.label("start2")
        a.call_label("pass")
        a.nop(3)
        a.label("stop2")
        a.halt()
        emit_check(a, "check", base, p)
        emit_pass(a, "pass", p)
        _, words = a.finalize(allow_loop_tail=True)
        s = ceva_sim.CevaSim(words, base_addr=0x1000, strict_timing=True, allow_loop_tail=True)
        for k, v in enumerate(tables(base, p.llr)[0]):
            s.write_u32(table + 4 * k, v)
        # The zero word is a code word; noise that turns a few per cent of the bits
        x = [[max(-127, min(127, round(rnd.gauss(40, sigma)))) for _ in range(COLS * Z)] for sigma in (24, 16)]
        turn = frames(base)
        said = [{}, {}]
        for c in range(COLS):
            for i in range(Z):
                w = sum((x[k][c * Z + (i + turn[c]) % Z] & 0xFFFF) << 16 * k for k in (0, 1))
                s.write_u32(p.llr + c * COL + 4 * i, w)
                s.write_u32(p.llr + c * COL + COL // 2 + 4 * i, w)
        # Poison `said` before pass 1 to prove `pass_first` never reads it
        for k in range(88 * VECS * 16):
            s.write_u32(p.said + 4 * k, 0xDEADDEAD)
        taken = []
        for n in range(4):
            want = [failing(base, v) for v in x]
            p0 = s.pkt
            s.halted = False
            s.run(start_addr=0x1000, stop_at={a.labels["start1"]}, max_packets=100000)
            mid = s.pkt
            got = s.read_u32(0x100)
            assert [got & 0xFFFF, got >> 16] == want, (got, want)
            if n == 0:
                s.run(start_addr=a.labels["start1"], stop_at={a.labels["stop1"]}, max_packets=s.pkt + 100000)
            else:
                s.run(start_addr=a.labels["start2"], stop_at={a.labels["stop2"]}, max_packets=s.pkt + 100000)
            taken.append((want, mid - p0, s.pkt - mid))
            x = [model(base, x[k], said[k], LESS[rate]) for k in (0, 1)]
            for c in range(COLS):
                for i in range(2 * Z):
                    w = s.read_u32(p.llr + c * COL + 4 * i)
                    for k in (0, 1):
                        v = w >> 16 * k & 0xFFFF
                        assert v == x[k][c * Z + (i + turn[c]) % Z] & 0xFFFF, (rate, n, c, i, k)
        print(f"{rate}: bit-exact; checks failing, packets for the check, for the pass:", *taken)
        print(f"  code {len(words) * 2} bytes")


if __name__ == "__main__":
    verify()
