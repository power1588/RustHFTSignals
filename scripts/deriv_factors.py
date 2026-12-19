#!/usr/bin/env python3
"""C5：衍生品因子的 Python 复刻（交叉校验）+ 合成数据生成。

- gen：生成合成 futures jsonl（markPrice 1s / OI 60s / forceOrder 确定性序列）
- run：与 examples/deriv_factors.rs 相同算法，产出同 schema 序列
- check：逐行比对 Rust/Python 输出（容差 1e-6）

用法：
  python3 scripts/deriv_factors.py gen <out.jsonl> [秒数=7200]
  python3 scripts/deriv_factors.py run <in.jsonl> <out.jsonl>
  python3 scripts/deriv_factors.py check <rust.jsonl> <py.jsonl>
"""
import json
import sys

import numpy as np


# ── 算法复刻（与 Rust 逐句对齐）──

def roll_z(samples):
    if len(samples) < 20:
        return None
    a = np.array([s[1] for s in samples], float)
    m, var = a.mean(), a.var()
    if var <= 1e-18:
        return None
    return float((a[-1] - m) / var ** 0.5)


class OiTracker:
    def __init__(self, win_ms=3_600_000, change_ms=300_000):
        self.win_ms, self.change_ms = win_ms, change_ms
        self.samples = []
        self.base = None

    def feed(self, ts, oi):
        if oi <= 0:
            return roll_z(self.samples), None
        dz = (oi - self.base[1]) / max(self.base[1], 1e-9) if self.base else None
        if self.base is None or ts - self.base[0] >= self.change_ms:
            self.base = (ts, oi)
        self.samples.append((ts, oi))
        self.samples = [s for s in self.samples if ts - s[0] <= self.win_ms]
        return roll_z(self.samples), dz


class BasisTracker:
    def __init__(self, win_ms=3_600_000):
        self.win_ms = win_ms
        self.samples = []

    def feed(self, ts, mark, index):
        if mark <= 0 or index <= 0:
            return roll_z(self.samples)
        b = (mark - index) / index * 1e4
        self.samples.append((ts, b))
        self.samples = [s for s in self.samples if ts - s[0] <= self.win_ms]
        return roll_z(self.samples)


class FundingZ:
    def __init__(self, win_ms=7 * 86_400_000):
        self.win_ms = win_ms
        self.samples = []

    def feed(self, ts, r):
        if not np.isfinite(r):
            return roll_z(self.samples)
        self.samples.append((ts, r))
        self.samples = [s for s in self.samples if ts - s[0] <= self.win_ms]
        return roll_z(self.samples)


class LiqFlow:
    def __init__(self, win_ms=300_000, spike_mult=5.0):
        self.win_ms, self.spike_mult = win_ms, spike_mult
        self.events, self.totals = [], []

    def feed(self, ts, side_sell, qty):
        if qty > 0:
            self.events.append((ts, qty if side_sell else -qty))
            self.totals.append((ts, qty))
            self.events = [e for e in self.events if ts - e[0] <= self.win_ms]
            self.totals = self.totals[-1000:]
        buy = sum(-e[1] for e in self.events if e[1] < 0)
        sell = sum(e[1] for e in self.events if e[1] > 0)
        total = buy + sell
        imb = (sell - buy) / total if total > 0 else None
        spike = False
        if qty > 0 and len(self.totals) >= 30:
            v = sorted(t[1] for t in self.totals)
            spike = qty > self.spike_mult * v[len(v) // 2]
        return imb, spike


def run(input_path, output_path):
    oi, basis, funding, liq = OiTracker(), BasisTracker(), FundingZ(), LiqFlow()
    cur = {"oi_z": None, "oi_dz": None, "basis_z": None, "funding_z": None, "liq_flow": None, "liq_spike": 0}
    out = []
    with open(input_path) as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            v = json.loads(line)
            stream = v.get("stream", "")
            d = v.get("data", {})
            if "@markPrice" in stream:
                ts = d.get("E", 0)
                cur["basis_z"] = basis.feed(ts, d.get("p", 0.0), d.get("i", 0.0))
                cur["funding_z"] = funding.feed(ts, d.get("r", float("nan")))
                out.append({"ts": ts, **cur})
            elif "@openInterest" in stream:
                cur["oi_z"], cur["oi_dz"] = oi.feed(v["recvTs"], d.get("openInterest", 0.0))
            elif "forceOrder" in stream:
                o = d.get("o", {})
                qty = o.get("z", o.get("q", 0.0))
                cur["liq_flow"], spike = liq.feed(v["recvTs"], o.get("S") == "SELL", qty)
                cur["liq_spike"] = 1 if spike else 0
    with open(output_path, "w") as f:
        for r in out:
            f.write(json.dumps(r) + "\n")
    print(f"run: {len(out)} rows -> {output_path}")


def gen(output_path, seconds=7200):
    import math
    rows = []
    t0 = 1_797_000_000_000
    for s in range(0, seconds, 1):  # markPrice @1s
        ts = t0 + s * 1000
        idx = 100.0 + 0.5 * math.sin(s / 600.0)
        mark = idx + (0.01 if s > seconds // 2 else 0.0)  # 后半段基差抬升
        r = 0.0001 + (0.00005 if s > seconds * 3 // 4 else 0.0)
        rows.append({"recvTs": ts, "stream": "btcusdc@markPrice@1s",
                     "data": {"e": "markPriceUpdate", "E": ts, "p": mark, "i": idx, "r": r}})
    for s in range(0, seconds, 60):  # OI @60s
        ts = t0 + s * 1000
        oi = 10000.0 + s * 0.5 + (200 if s > seconds // 2 else 0)
        rows.append({"recvTs": ts, "stream": "btcusdc@openInterest", "data": {"openInterest": oi, "time": ts}})
    for s in range(0, seconds, 30):  # forceOrder @30s + 尖峰 @300s
        ts = t0 + s * 1000
        side = "SELL" if (s // 30) % 2 == 0 else "BUY"
        qty = 100.0 if s % 300 == 0 else 1.0
        rows.append({"recvTs": ts, "stream": "!forceOrder@arr",
                     "data": {"e": "forceOrder", "E": ts, "o": {"s": "BTCUSDC", "S": side, "q": qty, "z": qty, "ap": "100", "X": "FILLED"}}})
    rows.sort(key=lambda r: r["recvTs"])
    with open(output_path, "w") as f:
        for r in rows:
            f.write(json.dumps(r) + "\n")
    print(f"gen: {len(rows)} rows -> {output_path}")


def check(rust_path, py_path):
    a = [json.loads(l) for l in open(rust_path)]
    b = [json.loads(l) for l in open(py_path)]
    assert len(a) == len(b), f"行数不一致 {len(a)} vs {len(b)}"
    fails = 0
    for ra, rb in zip(a, b):
        assert ra["ts"] == rb["ts"], f"ts 不一致 {ra['ts']} vs {rb['ts']}"
        for k in ["oi_z", "oi_dz", "basis_z", "funding_z", "liq_flow"]:
            va, vb = ra[k], rb[k]
            if va is None or vb is None:
                if va is not vb:
                    fails += 1
            elif abs(va - vb) > 1e-6:
                fails += 1
        if (ra["liq_spike"] or 0) != (rb["liq_spike"] or 0):
            fails += 1
    print(f"check: {len(a)} 行，{fails} 处不一致")
    return fails


if __name__ == "__main__":
    mode = sys.argv[1]
    if mode == "gen":
        gen(sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 7200)
    elif mode == "run":
        run(sys.argv[2], sys.argv[3])
    elif mode == "check":
        sys.exit(1 if check(sys.argv[2], sys.argv[3]) else 0)
    else:
        sys.exit("usage: gen/run/check")
