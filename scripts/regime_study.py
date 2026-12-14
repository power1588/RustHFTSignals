#!/usr/bin/env python3
"""T5-1 市场状态（regime）识别研究：震荡 / 上涨趋势 / 下跌趋势。

状态定义（可观测、无前视）：Kaufman 效率比
  ER(t) = |mid(t) − mid(t−W)| / Σ|Δmid|  ∈ [0,1]
  W=300s；ER≥thr 且 drift>0 → 上涨；ER≥thr 且 drift<0 → 下跌；否则震荡
  ER 高 = 单位路径波动里净位移大 = 趋势有效。

研究问题：
  R1 状态分布（多阈值）与持续性（persistence 基线）
  R2 前瞻状态可预测性：26 特征 → 未来 W 状态（CatBoost 3 类，混淆矩阵）
  R3 逆选择量化：1s 信号命中率按当前状态条件分解（逆势单的损失）

用法：python3 scripts/regime_study.py <btc_panel> <eth_panel> <out.md>
"""
import json
import sys

import numpy as np
from catboost import CatBoostClassifier, Pool

SIGNALS = [
    "microprice_offset", "obi_l5", "taker_s", "vwap_spread", "queue_race",
    "mlofi_l5", "net_passive_z", "microprice_gated", "spread_z", "trade_intensity_z",
    "trade_sign_acf", "rv_jump_ratio", "book_update_imbalance", "composite_alpha",
    "hawkes_flow", "top_imbalance",
]
RAWS = [
    "bid_qty", "ask_qty", "spread", "buy_vol_s", "sell_vol_s",
    "trades_last_step", "buys_last_step", "sells_last_step",
    "depth_bid_updates_s", "depth_ask_updates_s",
]
W_ROWS = 1200          # 300s @ 250ms
ER_THR = 0.30          # 趋势判定阈值
TRAIN_FRAC = 0.7
NAMES3 = ["下跌", "震荡", "上涨"]  # 0,1,2


def load_panel(path):
    rows, mids, tss = [], [], []
    with open(path) as f:
        for line in f:
            d = json.loads(line)
            sig = dict(zip(SIGNALS, d["rust"]))
            feats = [0.0 if sig[k] is None else sig[k] for k in SIGNALS]
            feats += [float(d[k]) for k in RAWS]
            rows.append(feats)
            mids.append(d["mid"])
            tss.append(d["ts"])
    return (np.array(tss, dtype=np.int64), np.array(mids, dtype=np.float64),
            np.array(rows, dtype=np.float64))


def er_regime(mid, w=W_ROWS, thr=ER_THR):
    """滚动（尾随，无前视）状态序列：0 跌 /1 震荡 /2 涨。"""
    n = len(mid)
    d = np.abs(np.diff(mid))
    # 滚动路径长度（窗口 w−1 步）
    csum = np.concatenate([[0.0], np.cumsum(d)])
    idx = np.arange(n)
    lo = np.clip(idx - w, 0, n)
    path = csum[idx] - csum[lo]              # 窗口 Σ|Δmid|
    drift = np.zeros(n)
    drift[w:] = mid[w:] - mid[:-w]
    er = np.where(path > 1e-9, np.abs(drift) / np.maximum(path, 1e-9), 0.0)
    regime = np.ones(n, dtype=np.int8)       # 默认震荡
    trend = er >= thr
    regime[trend & (drift > 0)] = 2
    regime[trend & (drift < 0)] = 0
    return regime, er


def forward_regime(mid, w=W_ROWS, thr=ER_THR):
    """前瞻状态（标签用，允许前视——它是预测目标）：[t, t+w] 窗口的状态。"""
    # 用「未来窗口的位移/路径」定义：等效于把尾随序列向前平移 w
    trail, _ = er_regime(mid, w, thr)
    fwd = np.ones(len(mid), dtype=np.int8)
    fwd[:-w] = trail[w:]
    fwd[-w:] = -1  # 尾部无未来窗口 → 排除
    return fwd


def labels_1s(ts, mid, spread, horizon=1000):
    y = np.zeros(len(ts), dtype=np.int8)
    fut_pos = np.searchsorted(ts, ts + horizon, side="left")
    valid = fut_pos < len(ts)
    fut_mid = np.where(valid, mid[np.clip(fut_pos, 0, len(ts) - 1)], np.nan)
    diff = fut_mid - mid
    thr = 0.5 * spread
    y[valid & (diff > thr)] = 1
    y[valid & (diff < -thr)] = -1
    return y


def main():
    btc_p, eth_p, out_md = sys.argv[1], sys.argv[2], sys.argv[3]
    L = []
    L.append("# T5-1 市场状态识别研究（震荡/上涨/下跌）")
    L.append("")
    L.append(f"- 状态定义：ER（W=300s）≥ {ER_THR} 判趋势，方向看 drift；尾随窗口（无前视）")
    L.append("- 前瞻目标：未来 300s 的状态（CatBoost 3 类，70/30 时间切分）")
    L.append("")

    for name, path in [("BTC", btc_p), ("ETH", eth_p)]:
        ts, mid, X = load_panel(path)
        reg, er = er_regime(mid)
        fwd = forward_regime(mid)

        # R1 分布 + 持续性
        counts = [100 * (reg == k).mean() for k in range(3)]
        persist = 100 * (fwd == reg)[fwd >= 0].mean()
        # R2 前瞻可预测性（类权重均衡：趋势类仅 3~7%，无权重时模型全预测震荡）
        valid = fwd >= 0
        m = valid
        Xf, yf = X[m], fwd[m]
        n_tr = int(len(yf) * TRAIN_FRAC)
        # 基线：当前状态直接当作未来状态
        base = 100 * (yf[n_tr:] == reg[m][n_tr:]).mean()
        mdl = CatBoostClassifier(
            iterations=300, depth=4, learning_rate=0.05, loss_function="MultiClass",
            random_seed=7, verbose=False, thread_count=4, auto_class_weights="Balanced",
        )
        mdl.fit(Pool(Xf[:n_tr], yf[:n_tr]))
        pred = mdl.predict(Xf[n_tr:]).flatten().astype(int)
        acc = 100 * (pred == yf[n_tr:]).mean()
        # 混淆矩阵
        cm = np.zeros((3, 3), int)
        for t, p in zip(yf[n_tr:], pred):
            cm[t, p] += 1
        recall = [100 * cm[k, k] / max(cm[k].sum(), 1) for k in range(3)]
        prec = [100 * cm[k, k] / max(cm[:, k].sum(), 1) for k in range(3)]
        # R3 模型信号的条件命中率：1s 模型（重训，与 alpha_gating 同配置）
        sp = X[:, SIGNALS.__len__() + 2]
        y1 = labels_1s(ts, mid, sp)
        lab = y1 != 0
        Xm, ym = X[lab], (y1[lab] == 1).astype(int)
        nm = int(len(ym) * TRAIN_FRAC)
        m1 = CatBoostClassifier(
            iterations=600, depth=6, learning_rate=0.05, loss_function="Logloss",
            random_seed=7, verbose=False, thread_count=4,
        )
        m1.fit(Pool(Xm[:nm], ym[:nm]))
        p1 = m1.predict_proba(X)[:, 1]  # 全行概率（OOS 段在后 30%）
        oos = int(len(ts) * TRAIN_FRAC)
        MARGIN = 0.20
        long_sig = p1 >= 0.5 + MARGIN   # 模型做多信号
        short_sig = p1 <= 0.5 - MARGIN  # 模型做空信号
        # OOS 且有标签的行上，按当前状态条件分解
        cond = np.arange(len(ts)) >= oos
        L.append(f"## {name}")
        L.append("")
        L.append(f"- 状态分布：下跌 {counts[0]:.1f}% / 震荡 {counts[1]:.1f}% / 上涨 {counts[2]:.1f}%；"
                 f"状态持续性（300s 后不变）：{persist:.1f}%")
        L.append(f"- 前瞻 300s 状态预测（类权重均衡）：persistence 基线 {base:.1f}% → CatBoost {acc:.1f}%")
        L.append(f"- 趋势类召回（涨/跌）：{recall[2]:.1f}% / {recall[0]:.1f}%（精确率 {prec[2]:.1f}% / {prec[0]:.1f}%；震荡召回 {recall[1]:.1f}%）")
        L.append("- 混淆矩阵（行=真值 跌/震荡/涨，列=预测）：")
        L.append("| 真值\\预测 | 跌 | 震荡 | 涨 |")
        L.append("|---|---|---|---|")
        for k in range(3):
            row = " | ".join(str(cm[k, j]) for j in range(3))
            L.append(f"| {NAMES3[k]} | {row} |")
        # 条件命中率
        L.append("")
        L.append(f"- 1s 模型信号（margin {MARGIN}，OOS 后 30%）命中率按当前状态条件分解：")
        L.append("| 当前状态 | 做多信号命中 | 做空信号命中 | 做多信号数 | 做空信号数 |")
        L.append("|---|---|---|---|---|")
        for k in range(3):
            sel = (reg == k) & cond & lab
            ls = sel & long_sig
            ss = sel & short_sig
            hl = 100 * (y1[ls] == 1).mean() if ls.sum() else float("nan")
            hs = 100 * (y1[ss] == -1).mean() if ss.sum() else float("nan")
            L.append(f"| {NAMES3[k]} | {hl:.1f}% | {hs:.1f}% | {int(ls.sum())} | {int(ss.sum())} |")
        L.append("")
        print(f"{name}: 分布 {counts[0]:.1f}/{counts[1]:.1f}/{counts[2]:.1f}% "
              f"persistence {persist:.1f}% | 前瞻: base {base:.1f}% → CB {acc:.1f}% "
              f"(召回 涨{recall[2]:.0f}/跌{recall[0]:.0f}/震{recall[1]:.0f})")

    with open(out_md, "w") as f:
        f.write("\n".join(L) + "\n")
    print("report written:", out_md)


if __name__ == "__main__":
    main()
