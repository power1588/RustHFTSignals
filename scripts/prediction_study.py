#!/usr/bin/env python3
"""T8 预测能力研究：多 horizon × 消融 × 时序增强 × 基线对照。

研究问题：
  P1 预测力随 horizon 的衰减曲线（250ms~10s）
  P2 冗余簇消融：去重后的精简面板是否保住 AUC（面板可维护性）
  P3 时序增强：滞后收益/滞后信号特征带来多少增量
  P4 朴素基线：动量（过去收益符号）与单信号对照——模型的净增量
  P5 IC（概率与实现的符号收益的 Spearman 相关）

口径：BTC 70/30 时间切分训练；ETH 后 30% 为迁移；CatBoost 100×4（T3-4 生产选型）。
用法：python3 scripts/prediction_study.py <btc_panel> <eth_panel> <out.md>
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
# 消融：剔除 ρ≥0.87 冗余簇成员（正交性研究 2026-12-15）
DROP = {"queue_race", "microprice_gated", "composite_alpha", "top_imbalance"}
LAGS = ["r_1s", "r_2s", "r_5s", "top_imb_l1s", "taker_s_l1s", "hawkes_l1s"]
TRAIN_FRAC = 0.7
HORIZONS = [250, 500, 1000, 2000, 5000, 10000]


def load_panel(path):
    rows, mids, tss, sps, sigs = [], [], [], [], {}
    with open(path) as f:
        for line in f:
            d = json.loads(line)
            sig = dict(zip(SIGNALS, d["rust"]))
            rows.append([0.0 if sig[k] is None else sig[k] for k in SIGNALS]
                        + [float(d[k]) for k in RAWS])
            mids.append(d["mid"])
            tss.append(d["ts"])
            sps.append(d["spread"])
    return (np.array(tss, np.int64), np.array(mids, float),
            np.array(sps, float), np.array(rows, float))


def labels_for(ts, mid, spread, horizon):
    y = np.zeros(len(ts), np.int8)
    fut = np.searchsorted(ts, ts + horizon, side="left")
    valid = fut < len(ts)
    fm = np.where(valid, mid[np.clip(fut, 0, len(mid) - 1)], np.nan)
    dm = fm - mid
    thr = 0.5 * spread
    y[valid & (dm > thr)] = 1
    y[valid & (dm < -thr)] = -1
    return y


def rank_auc(y, p):
    order = np.argsort(p)
    ranks = np.empty(len(p))
    ranks[order] = np.arange(1, len(p) + 1)
    pos = y == 1
    n1, n0 = pos.sum(), (~pos).sum()
    if n1 == 0 or n0 == 0:
        return float("nan")
    return (ranks[pos].sum() - n1 * (n1 + 1) / 2) / (n1 * n0)


def spearman(a, b):
    ra = np.argsort(np.argsort(a))
    rb = np.argsort(np.argsort(b))
    ra = (ra - ra.mean()) / (ra.std() + 1e-12)
    rb = (rb - rb.mean()) / (rb.std() + 1e-12)
    return float((ra * rb).mean())


def make_lag_features(mid, X):
    """滞后特征（全部后向，无前视）：r_*s 单位 bp。"""
    n = len(mid)
    r1 = np.zeros(n)
    r2 = np.zeros(n)
    r5 = np.zeros(n)
    r1[4:] = (mid[4:] - mid[:-4]) / mid[:-4] * 1e4
    r2[8:] = (mid[8:] - mid[:-8]) / mid[:-8] * 1e4
    r5[20:] = (mid[20:] - mid[:-20]) / mid[:-20] * 1e4
    ti = X[:, SIGNALS.index("top_imbalance")]
    tk = X[:, SIGNALS.index("taker_s")]
    hw = X[:, SIGNALS.index("hawkes_flow")]
    lag = np.zeros((n, 6))
    lag[4:, 0] = r1[4:]
    lag[8:, 1] = r2[8:]
    lag[20:, 2] = r5[20:]
    lag[4:, 3] = ti[:-4]
    lag[4:, 4] = tk[:-4]
    lag[4:, 5] = hw[:-4]
    return lag


def eval_model(Xtr, ytr, Xte, yte, Xeth, yeth, ret_eth):
    mdl = CatBoostClassifier(
        iterations=100, depth=4, learning_rate=0.05, loss_function="Logloss",
        random_seed=7, verbose=False, thread_count=4,
    )
    mdl.fit(Pool(Xtr, ytr))
    p = mdl.predict_proba(Xte)[:, 1]
    pe = mdl.predict_proba(Xeth)[:, 1]
    return (rank_auc(yte, p), rank_auc(yeth, pe), spearman(p, yte * 2 - 1), spearman(pe, yeth * 2 - 1))


def main():
    btc_p, eth_p, out_md = sys.argv[1], sys.argv[2], sys.argv[3]
    ts, mid, sp, X = load_panel(btc_p)
    ts_e, mid_e, sp_e, Xe = load_panel(eth_p)
    L = ["# T8 预测能力研究（多 horizon / 消融 / 时序增强 / 基线）", ""]
    L.append(f"- 数据：24h 双币面板；BTC 70/30 切分训练 CatBoost 100×4；迁移 = BTC 模型 → ETH 后 30%")
    L.append("- 基线（无训练）：taker_s / microprice_offset 符号；动量 = 过去 1s/5s 收益符号")
    L.append("")

    # 特征集
    keep = [i for i, k in enumerate(SIGNALS) if k not in DROP]
    lag_btc = make_lag_features(mid, X)
    lag_eth = make_lag_features(mid_e, Xe)
    sets = {
        "FULL-26": (X, Xe),
        "LEAN-22(去冗余)": (np.hstack([X[:, keep], X[:, 16:]]), np.hstack([Xe[:, keep], Xe[:, 16:]])),
        "FULL+LAG-32": (np.hstack([X, lag_btc]), np.hstack([Xe, lag_eth])),
        "LEAN+LAG-28": (np.hstack([X[:, keep], X[:, 16:], lag_btc]),
                        np.hstack([Xe[:, keep], Xe[:, 16:], lag_eth])),
    }

    # 基线（horizon 无关，逐 horizon 计算）
    r1 = np.zeros(len(mid)); r5 = np.zeros(len(mid))
    r1[4:] = (mid[4:] - mid[:-4]) / mid[:-4] * 1e4
    r5[20:] = (mid[20:] - mid[:-20]) / mid[:-20] * 1e4

    L.append("## P1/P4 AUC × horizon（BTC OOS / ETH 迁移）")
    L.append("")
    hdr = ["horizon", "n_lab"]
    for name in sets:
        hdr.append(f"{name} OOS|迁移")
    hdr += ["taker_s", "microprice", "动量1s", "动量5s"]
    L.append("| " + " | ".join(hdr) + " |")
    L.append("|" + "---|" * len(hdr))
    print(" | ".join(hdr))
    for h in HORIZONS:
        y = labels_for(ts, mid, sp, h)
        ye = labels_for(ts_e, mid_e, sp_e, h)
        m, me = y != 0, ye != 0
        km = int(m.sum() * TRAIN_FRAC)
        kme = int(me.sum() * TRAIN_FRAC)
        oos = int(len(ts) * TRAIN_FRAC)  # OOS 起点按全行时间对齐
        row = [f"{h}ms", f"{int(m.sum()):,}"]
        Xo = X[m][km:]
        yo = (y[m][km:] == 1).astype(int)
        # 对齐：OOS 用 labeled 的后 30%（时间序保持）
        for name, (A, Ae) in sets.items():
            Xtr = A[m][:km]
            ytr = (y[m][:km] == 1).astype(int)
            Xte = A[m][km:]
            Xeth = Ae[me][kme:]
            yeth = (ye[me][kme:] == 1).astype(int)
            ret_eth = None
            auc_o, auc_t, ic_o, ic_t = eval_model(Xtr, ytr, Xte, yo, Xeth, yeth, ret_eth)
            row.append(f"{auc_o:.3f} / {auc_t:.3f}")
        # 基线
        mo = m.copy()
        mo[:oos] = False  # OOS 段
        b_tk = rank_auc((y[mo] == 1).astype(int), X[mo, SIGNALS.index("taker_s")])
        b_mp = rank_auc((y[mo] == 1).astype(int), X[mo, SIGNALS.index("microprice_offset")])
        b_m1 = rank_auc((y[mo] == 1).astype(int), r1[mo])
        b_m5 = rank_auc((y[mo] == 1).astype(int), r5[mo])
        row += [f"{b_tk:.3f}", f"{b_mp:.3f}", f"{b_m1:.3f}", f"{b_m5:.3f}"]
        L.append("| " + " | ".join(row) + " |")
        print(" | ".join(row))
    L.append("")
    L.append("- 动量基线 < 0.5 时为反转结构（过去 1s 收益符号对 250ms 标签反向）——见 P4 洞察")
    L.append("- 模型 vs 最强基线的差 = 特征与模型的净增量")
    with open(out_md, "w") as f:
        f.write("\n".join(L) + "\n")
    print("report written:", out_md)


if __name__ == "__main__":
    main()
