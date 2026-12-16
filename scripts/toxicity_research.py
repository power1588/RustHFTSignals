#!/usr/bin/env python3
"""A3 (SPEC_MAKER_V2): 事件级 VPIN + maker 填单 markout 条件研究。

数据：USDC 永续 aggTrades（scripts/fetch_aggtrades.py 产出的 jsonl）。

口径：
- 假想 maker 成交：每笔 aggTrade i 视为打在我方挂单上——m=true（taker 卖进买侧）
  → 我方被动买入 @p_i；m=false → 被动卖出 @p_i
- markout（bp，对我方有利为正）：买入 = (p_future − p_i)/p_i×1e4；
  卖出 = (p_i − p_future)/p_i×1e4；p_future = t+Δ 之后首笔成交价
- 事件级 VPIN：体钟桶（V BTC/桶）滚动 n 桶 |Vb−Vs|/V 均值，在每桶关闭时更新
- 短期流方向：过去 30s 净 taker 量符号（OBI 的成交侧代理，无簿数据时的替代）

研究问题：
  R1 平均 markout（对照 HYV 的 −0.5bp@60s 常数）
  R2 markout 按 VPIN 分位数条件分解（VPIN 是否分离好坏成交）
  R3 markout 按流方向一致性分解（顺流挂单 vs 逆流挂单）
  R4 按 taker 单量分解（大单毒性）
  R5 VPIN 对后续 60s 价格位移幅度的预测力

用法：python3 scripts/toxicity_research.py <file.jsonl> [<file2> ...] <out.md>
"""
import json
import sys

import numpy as np

BUCKET_V = 5.0        # BTC/桶
N_BUCKETS = 50
FLOW_WIN_S = 30.0     # 流方向窗口
HORIZONS = [1000, 5000, 60000]
MARKOUT_SAMPLE = 1    # 每笔都算（1）；数据过大时调大


def load(path):
    ts, px, qty, m = [], [], [], []
    with open(path) as f:
        for line in f:
            d = json.loads(line)
            ts.append(d["ts"])
            px.append(d["price"])
            qty.append(d["qty"])
            m.append(d["m"])
    return (np.array(ts, np.int64), np.array(px, float),
            np.array(qty, float), np.array(m, bool))


def event_vpin(ts, qty, m):
    """事件级 VPIN：返回 (桶关闭时间数组, 桶时刻 VPIN 值数组)。"""
    taker_buy = np.where(m, 0.0, qty)   # m=false → taker 买
    taker_sell = np.where(m, qty, 0.0)
    cum_b = np.concatenate([[0.0], np.cumsum(taker_buy)])
    cum_s = np.concatenate([[0.0], np.cumsum(taker_sell)])
    cum_t = cum_b + cum_s
    # 桶边界：cum_t 跨越 k*V 的首事件索引
    n_buckets_total = int(cum_t[-1] // BUCKET_V)
    edges = np.searchsorted(cum_t, np.arange(1, n_buckets_total + 1) * BUCKET_V, side="left")
    edges = edges[(edges > 0) & (edges < len(ts))]
    bkt_ts, bkt_imb = [], []
    from collections import deque
    window = deque(maxlen=N_BUCKETS)
    prev = 0
    for e in edges:
        vb = cum_b[e] - cum_b[prev]
        vs = cum_s[e] - cum_s[prev]
        tot = vb + vs
        if tot > 0:
            window.append(abs(vb - vs) / tot)
        if len(window) >= N_BUCKETS // 2:
            bkt_ts.append(ts[e - 1])
            bkt_imb.append(float(np.mean(window)))
        prev = e
    return np.array(bkt_ts, np.int64), np.array(bkt_imb, float)


def main():
    files = sys.argv[1:-1]
    out_md = sys.argv[-1]
    L = ["# A3: 事件级毒流研究（USDC 永续 aggTrades）", ""]
    for path in files:
        ts, px, qty, m = load(path)
        name = path.split("/")[-1]
        L.append(f"## {name}（{len(ts):,} 笔）")
        L.append("")

        # 事件级 VPIN
        vt, vv = event_vpin(ts, qty, m)
        # 短期流方向（30s 净 taker 量）：滚动和
        tb = np.where(m, 0.0, qty)
        tsd = np.concatenate([[0.0], np.diff(ts)]) / 1000.0
        # 30s 滚动净流（前缀和 + searchsorted）
        cum_net = np.concatenate([[0.0], np.cumsum(tb - np.where(m, qty, 0.0))])
        lo = np.searchsorted(ts, ts - FLOW_WIN_S * 1000, side="left")
        net30 = cum_net[np.arange(len(ts))] - cum_net[lo]

        # 假想 maker 成交的 markout
        side = np.where(m, 1.0, -1.0)  # 我方被动方向：m=true → 我买(+1)
        for h in HORIZONS:
            fut_idx = np.searchsorted(ts, ts + h, side="left")
            valid = fut_idx < len(ts)
            fut_px = np.where(valid, px[np.clip(fut_idx, 0, len(px) - 1)], np.nan)
            mk = side * (fut_px - px) / px * 1e4
            mk = mk[valid]
            sel = np.arange(len(ts))[valid][::MARKOUT_SAMPLE]
            mk_s = mk[::MARKOUT_SAMPLE]
            # 条件：VPIN 分位（桶时刻插值到成交流）
            if len(vv) > 10:
                v_at = vv[np.searchsorted(vt, ts[sel], side="right") - 1]
                ok = np.arange(len(vv))[np.searchsorted(vt, ts[sel], side="right") - 1] >= 0
                has_v = v_at > 0
            else:
                has_v = np.zeros(len(sel), bool)
            # 流方向一致性：顺流（被动方向与净流同向）
            flow_dir = np.sign(net30[sel])
            agree = np.sign(side[sel]) == flow_dir
            # 单量分层（大小单：> 桶均量×5）
            big = qty[sel] > np.mean(qty) * 5

            q_str = ""
            if has_v.sum() > 100:
                qs = np.quantile(v_at[has_v], [0.2, 0.4, 0.6, 0.8])
                vq = np.digitize(v_at[has_v], qs)
                means = [f"{mk_s[has_v][vq == k].mean():+.2f}" for k in range(5)]
                q_str = " | VPIN Q1~Q5: " + " / ".join(means)
            L.append(f"- markout @{h//1000}s：均值 **{mk_s.mean():+.2f}bp**（p25 {np.percentile(mk_s,25):+.2f} / p75 {np.percentile(mk_s,75):+.2f}）{q_str}")
            L.append(f"  - 顺流挂单 {mk_s[agree].mean():+.2f}bp（n={agree.sum():,}） vs 逆流 {mk_s[~agree].mean():+.2f}bp（n={(~agree).sum():,}）")
            if big.sum() > 100:
                L.append(f"  - 大单对手（>5×均量）{mk_s[big].mean():+.2f}bp（n={big.sum():,}） vs 普通单 {mk_s[~big].mean():+.2f}bp")
            print(f"{name} @{h//1000}s: mean {mk_s.mean():+.2f}bp | 顺流 {mk_s[agree].mean():+.2f} 逆流 {mk_s[~agree].mean():+.2f}{q_str[:80]}")

        # R5: VPIN 对后续 60s 位移幅度
        if len(vv) > 50:
            k = np.searchsorted(ts, vt + 60000, side="left")
            valid = k < len(ts)
            move = np.abs(px[np.clip(k, 0, len(px) - 1)] - px[np.searchsorted(ts, vt, side="right") - 1]) / px[0] * 1e4
            med = np.median(vv)
            hi = vv > med
            L.append(f"- VPIN>中位 后 60s |位移|：{move[hi & valid].mean():.2f}bp vs VPIN≤中位 {move[~hi & valid].mean():.2f}bp（毒性→波动）")
            print(f"{name}: VPIN hi/lo 60s|move| {move[hi & valid].mean():.2f} vs {move[~hi & valid].mean():.2f}bp")
        L.append("")
    with open(out_md, "w") as f:
        f.write("\n".join(L) + "\n")
    print("report written:", out_md)


if __name__ == "__main__":
    main()
