#!/usr/bin/env python3
"""A5: 导出 maker v2 门控信号（供 hft-runner 消费）。

门控设计（A3 裁决）：
  - side：流方向门控（条件化）——净流强单边时只允许「逆流侧」报价（均值回复捕获，
    4/6 数据集支持；ETH 反转日提醒：生产按币种条件化，此处输出原始门）
  - pull：大单回避（无条件，6/6 一致）——近 10s 内 ≥3 步出现 >5×滚动中位的成交步 → 撤单冷却
  - w：VPIN 宽度（BTC 有效）——VPIN > 中位 +1 tick、> p75 +2 tick

输入：17 信号面板 jsonl（factor_dump 产出，需含 vpin）
输出：变化点 jsonl {"ts":ms,"side":-1|0|1,"w":0|1|2,"pull":0|1}
用法：python3 scripts/export_gate_signals.py <panel.jsonl> <gate_out.jsonl>
"""
import json
import sys

import numpy as np

STEP_MS = 250
FLOW_ROWS = 120          # 30s 净流窗口
BIG_LOOKBACK = 40        # 大单回看 10s
BIG_MIN_COUNT = 3        # 触发撤单的大单步数
BIG_MULT = 5.0           # 大单倍数（>5×滚动中位）


def main():
    panel_p, out_p = sys.argv[1], sys.argv[2]
    ts, buy_s, sell_s, vpin, mid = [], [], [], [], []
    book_ch = {k: [] for k in ["microprice_offset", "obi_l5", "top_imbalance", "book_slow_ema", "book_update_imbalance"]}
    flow_ch = {k: [] for k in ["taker_s", "hawkes_flow", "mlofi_l5", "net_passive_z", "trade_run", "trade_sign_acf"]}
    with open(panel_p) as f:
        for line in f:
            d = json.loads(line)
            ts.append(d["ts"])
            buy_s.append(float(d["buy_vol_s"]))
            sell_s.append(float(d["sell_vol_s"]))
            mid.append(d["mid"])
            sig = dict(zip(
                ["microprice_offset", "obi_l5", "taker_s", "vwap_spread", "queue_race",
                 "mlofi_l5", "net_passive_z", "microprice_gated", "spread_z", "trade_intensity_z",
                 "trade_sign_acf", "rv_jump_ratio", "book_update_imbalance", "composite_alpha",
                 "hawkes_flow", "vpin", "top_imbalance"], d["rust"]))
            vpin.append(sig["vpin"])
            for k in book_ch:
                v = sig.get(k)
                book_ch[k].append(0.0 if v is None else v)
            for k in flow_ch:
                v = sig.get(k)
                flow_ch[k].append(0.0 if v is None else v)
    ts = np.array(ts, np.int64)
    buy_s = np.array(buy_s)
    sell_s = np.array(sell_s)
    mid = np.array(mid)
    vpin = np.array([0.0 if v is None else v for v in vpin])
    n = len(ts)

    # 30s 净流（每步体积 = 短窗速率×步长）
    step_buy = buy_s * STEP_MS / 1000.0
    step_sell = sell_s * STEP_MS / 1000.0
    cum_net = np.concatenate([[0.0], np.cumsum(step_buy - step_sell)])
    lo = np.clip(np.arange(n) - FLOW_ROWS, 0, n)
    net30 = cum_net[np.arange(n)] - cum_net[lo]
    q60 = np.quantile(np.abs(net30), 0.6)
    side = np.where(net30 > q60, -1, np.where(net30 < -q60, 1, 0)).astype(int)
    # 平滑：与前后不一致的孤立翻转保留（简单门，不做滞回）

    # 大单回避
    step_vol = step_buy + step_sell
    med = np.median(step_vol[step_vol > 0]) if (step_vol > 0).any() else 1.0
    big = step_vol > BIG_MULT * med
    big_cnt = np.convolve(big.astype(int), np.ones(BIG_LOOKBACK, int), "full")[:n]
    pull = (big_cnt >= BIG_MIN_COUNT).astype(int)

    # VPIN 宽度
    med_v = np.median(vpin[vpin > 0]) if (vpin > 0).any() else 0.0
    p75_v = np.quantile(vpin[vpin > 0], 0.75) if (vpin > 0).any() else 1.0
    w = np.where(vpin > p75_v, 2, np.where(vpin > med_v, 1, 0)).astype(int)

    # T12 一致度（第二层门控）：簿/流/动量三通道证词均值，量化到 1/6 步（控制变化点数）
    book_t = sum(np.sign(v) for v in book_ch.values()) / len(book_ch)
    flow_t = sum(np.sign(v) for v in flow_ch.values()) / len(flow_ch)
    r1 = np.zeros(n)
    r1[4:] = (mid[4:] - mid[:-4]) / mid[:-4]
    mom_t = np.sign(r1)
    cons = (book_t + flow_t + mom_t) / 3.0
    cons_q = np.round(cons * 6) / 6  # 量化 1/6

    # 变化点输出
    with open(out_p, "w") as out:
        prev = None
        for i in range(n):
            cur = (int(side[i]), int(w[i]), int(pull[i]), float(cons_q[i]))
            if cur != prev:
                out.write(json.dumps({"ts": int(ts[i]), "side": cur[0], "w": cur[1], "pull": cur[2], "cons": cur[3]}) + "\n")
                prev = cur
    print(f"gate written: {out_p} | side≠0 {100 * (side != 0).mean():.1f}% | pull {100 * pull.mean():.1f}% | w>0 {100 * (w > 0).mean():.1f}% | 强反向一致(|cons|≥0.34) {100 * (np.abs(cons_q) >= 0.34).mean():.1f}%")


if __name__ == "__main__":
    main()
