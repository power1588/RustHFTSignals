#!/usr/bin/env python3
"""T5-2 regime 门控信号导出：用尾随 ER 状态压制逆势单。

- 状态：尾随 ER（W=300s, thr=0.3）→ 下跌/震荡/上涨（无前视）
- 变体 A（block counter-trend）：下跌状态把做多信号概率压到 0.5 以下禁多；
  上涨状态把做空信号概率抬到 0.5 以上禁空；震荡不动
- 输入：模型 OOS 信号文件（{"ts","prob"}），按 ts 对齐状态
用法：python3 scripts/regime_gate_signals.py <btc_panel> <signal_in> <signal_out>
"""
import json
import sys

import numpy as np

W_ROWS = 1200
ER_THR = 0.30


def main():
    panel_p, sig_in, sig_out = sys.argv[1], sys.argv[2], sys.argv[3]
    # 从面板提取 mid 序列（与信号同一时间线）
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
    lo = np.clip(idx - W_ROWS, 0, n)
    path = csum[idx] - csum[lo]
    drift = np.zeros(n)
    drift[W_ROWS:] = mid[W_ROWS:] - mid[:-W_ROWS]
    er = np.where(path > 1e-9, np.abs(drift) / np.maximum(path, 1e-9), 0.0)
    regime = np.ones(n, dtype=np.int8)  # 1=震荡
    trend = er >= ER_THR
    regime[trend & (drift > 0)] = 2
    regime[trend & (drift < 0)] = 0

    n_block_long = n_block_short = n = 0
    with open(sig_in) as f, open(sig_out, "w") as out:
        for line in f:
            s = json.loads(line)
            ts, p = s["ts"], s["prob"]
            # 对齐状态：ts 所在面板行
            i = int(np.searchsorted(tss, ts, side="right")) - 1
            r = regime[max(i, 0)] if i >= 0 else 1
            if r == 0 and p > 0.5:  # 下跌 → 禁多
                p = 0.5
                n_block_long += 1
            elif r == 2 and p < 0.5:  # 上涨 → 禁空
                p = 0.5
                n_block_short += 1
            n += 1
            out.write(json.dumps({"ts": ts, "prob": round(p, 6)}) + "\n")
    print(f"signals: {n} | 下跌禁多 {n_block_long} | 上涨禁空 {n_block_short} -> {sig_out}")


if __name__ == "__main__":
    main()
