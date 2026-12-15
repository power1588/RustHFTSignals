#!/usr/bin/env python3
"""导出尾随 ER 状态序列（供 hft-runner 双层组合消费）。

- 尾随 Kaufman ER（无前视）→ regime ∈ {−1 跌, 0 震, +1 涨}
- 与面板同一时间线；输出 {"ts":ms,"regime":-1|0|1}
用法：python3 scripts/export_regime_series.py <panel> <out.jsonl> [W_sec=60] [thr=0.3]
"""
import json
import sys

import numpy as np


def main():
    panel_p, out_p = sys.argv[1], sys.argv[2]
    w_sec = float(sys.argv[3]) if len(sys.argv) > 3 else 60.0
    thr = float(sys.argv[4]) if len(sys.argv) > 4 else 0.30
    w_rows = int(w_sec * 4)  # 250ms 网格

    tss, mids = [], []
    with open(panel_p) as f:
        for line in f:
            d = json.loads(line)
            tss.append(d["ts"])
            mids.append(d["mid"])
    tss = np.array(tss, dtype=np.int64)
    mid = np.array(mids, dtype=np.float64)
    n = len(mid)

    d = np.abs(np.diff(mid))
    csum = np.concatenate([[0.0], np.cumsum(d)])
    idx = np.arange(n)
    lo = np.clip(idx - w_rows, 0, n)
    path = csum[idx] - csum[lo]
    drift = np.zeros(n)
    drift[w_rows:] = mid[w_rows:] - mid[:-w_rows]
    er = np.where(path > 1e-9, np.abs(drift) / np.maximum(path, 1e-9), 0.0)
    regime = np.zeros(n, dtype=np.int8)
    trend = er >= thr
    regime[trend & (drift > 0)] = 1
    regime[trend & (drift < 0)] = -1

    # 状态变化才输出（runner 按时间推进消费）
    with open(out_p, "w") as out:
        prev = None
        for i in range(n):
            r = int(regime[i])
            if r != prev:
                out.write(json.dumps({"ts": int(tss[i]), "regime": r}) + "\n")
                prev = r
    dist = [100 * (regime == k).mean() for k in (-1, 0, 1)]
    print(f"W={w_sec}s thr={thr}: 跌 {dist[0]:.1f}% / 震 {dist[1]:.1f}% / 涨 {dist[2]:.1f}% -> {out_p}")


if __name__ == "__main__":
    main()
