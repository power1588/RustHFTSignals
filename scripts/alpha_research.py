#!/usr/bin/env python3
"""T3 alpha 研究：CatBoost + SHAP 特征筛选与跨资产迁移（加密微观结构 2026 方法复现）。

输入：factor_dump.rs 导出的全序列特征面板（15 信号 + 原始输入）
任务：未来中间价方向（上/下，|Δmid| > 0.5×spread，flat 剔除），1s / 5s 两个 horizon
设计：
  - 时间切分：前 70% 训练、后 30% 测试（无前视）
  - 同资产 OOS AUC + 跨资产迁移 AUC（BTC↔ETH，文献「普适特征」假设的实测）
  - SHAP 特征重要性（跨资产排序稳定性）
用法：
  python3 scripts/alpha_research.py <btc_panel.jsonl> <eth_panel.jsonl> [out.md]
"""
import json
import math
import sys
from bisect import bisect_left

import numpy as np
from catboost import CatBoostClassifier, Pool

SIGNALS = [
    "microprice_offset", "obi_l5", "taker_s", "vwap_spread", "queue_race",
    "mlofi_l5", "net_passive_z", "microprice_gated", "spread_z", "trade_intensity_z",
    "trade_sign_acf", "rv_jump_ratio", "book_update_imbalance", "composite_alpha",
    "top_imbalance",
]
RAWS = [
    "bid_qty", "ask_qty", "spread", "buy_vol_s", "sell_vol_s",
    "trades_last_step", "buys_last_step", "sells_last_step",
    "depth_bid_updates_s", "depth_ask_updates_s",
]
FEATURES = SIGNALS + RAWS

HORIZONS = [1000, 5000]
TRAIN_FRAC = 0.7


def load_panel(path):
    rows = []
    with open(path) as f:
        for line in f:
            d = json.loads(line)
            sig = dict(zip(SIGNALS, d["rust"]))
            feats = [0.0 if sig[k] is None else sig[k] for k in SIGNALS]
            feats += [float(d[k]) for k in RAWS]
            rows.append((d["ts"], d["mid"], d["spread"], feats))
    ts = np.array([r[0] for r in rows], dtype=np.int64)
    mid = np.array([r[1] for r in rows], dtype=np.float64)
    spread = np.array([r[2] for r in rows], dtype=np.float64)
    X = np.array([r[3] for r in rows], dtype=np.float64)
    return ts, mid, spread, X


def labels_for(ts, mid, spread, horizon):
    """+1 / -1 / 0(flat)；t+h 之后第一条已知中间价（与 harness 二分同口径）"""
    y = np.zeros(len(ts), dtype=np.int8)
    idxs = np.arange(len(ts))
    targets = ts + horizon
    fut_pos = np.searchsorted(ts, targets, side="left")
    valid = fut_pos < len(ts)
    fut_mid = np.where(valid, mid[np.clip(fut_pos, 0, len(ts) - 1)], np.nan)
    diff = fut_mid - mid
    thr = 0.5 * spread
    y[valid & (diff > thr)] = 1
    y[valid & (diff < -thr)] = -1
    y[~valid] = 0
    return y


def train_eval(Xtr, ytr, Xte, yte, seed=7):
    model = CatBoostClassifier(
        iterations=600,
        depth=6,
        learning_rate=0.05,
        loss_function="Logloss",
        random_seed=seed,
        verbose=False,
        thread_count=4,
    )
    model.fit(Pool(Xtr, ytr))
    probs = model.predict_proba(Xte)[:, 1]
    # 秩 AUC（无 scipy 依赖）
    order = np.argsort(probs, kind="mergesort")
    ranks = np.empty_like(order, dtype=np.float64)
    ranks[order] = np.arange(1, len(probs) + 1)
    n_pos = int((yte == 1).sum())
    n_neg = int((yte == 0).sum())
    if n_pos == 0 or n_neg == 0:
        return model, float("nan")
    auc = (ranks[yte == 1].sum() - n_pos * (n_pos + 1) / 2.0) / (n_pos * n_neg)
    return model, float(auc)


def shap_importance(model, X, n=8000):
    """SHAP 均值 |贡献| 排序（抽样）"""
    idx = np.random.RandomState(7).choice(len(X), min(n, len(X)), replace=False)
    shap = model.get_feature_importance(Pool(X[idx]), type="ShapValues")
    imp = np.abs(shap[:, :-1]).mean(axis=0)
    return dict(zip(FEATURES, imp))


def main():
    btc_path, eth_path = sys.argv[1], sys.argv[2]
    out_path = sys.argv[3] if len(sys.argv) > 3 else None

    panels = {}
    for name, path in [("BTC", btc_path), ("ETH", eth_path)]:
        ts, mid, spread, X = load_panel(path)
        panels[name] = (ts, mid, spread, X)
        print(f"{name}: {len(ts)} rows")

    results = {}
    shaps = {}
    for h in HORIZONS:
        for name in ("BTC", "ETH"):
            ts, mid, spread, X = panels[name]
            y = labels_for(ts, mid, spread, h)
            mask = y != 0
            yb = (y[mask] == 1).astype(int)
            Xm = X[mask]
            n_tr = int(len(yb) * TRAIN_FRAC)
            model, auc = train_eval(Xm[:n_tr], yb[:n_tr], Xm[n_tr:], yb[n_tr:])
            results[(name, name, h)] = auc
            shaps[(name, h)] = shap_importance(model, Xm[n_tr:])
            print(f"{name} {h}ms: n={mask.sum()} (up={yb.sum()}), OOS AUC={auc:.4f}")

    # 跨资产迁移：BTC 训练 → ETH 测试（时间切分同口径）
    for h in HORIZONS:
        for tr, te in [("BTC", "ETH"), ("ETH", "BTC")]:
            ts_tr, mid_tr, spread_tr, X_tr = panels[tr]
            ts_te, mid_te, spread_te, X_te = panels[te]
            y_tr = labels_for(ts_tr, mid_tr, spread_tr, h)
            y_te = labels_for(ts_te, mid_te, spread_te, h)
            m_tr, m_te = y_tr != 0, y_te != 0
            Xtr, ytr = X_tr[m_tr], (y_tr[m_tr] == 1).astype(int)
            Xte, yte = X_te[m_te], (y_te[m_te] == 1).astype(int)
            n_tr = int(len(ytr) * TRAIN_FRAC)
            _, auc = train_eval(Xtr[:n_tr], ytr[:n_tr], Xte, yte)
            results[(tr, te, h)] = auc
            print(f"迁移 {tr}->{te} {h}ms: AUC={auc:.4f}")

    # 报告
    lines = ["# T3 Alpha 研究报告：CatBoost + SHAP 特征筛选", ""]
    lines.append(f"- 数据：24h 双币特征面板（BTC {len(panels['BTC'][0])} 行 / ETH {len(panels['ETH'][0])} 行，250ms 网格，无前视时间切分 70/30）")
    lines.append(f"- 特征：{len(FEATURES)} 个（15 信号 + 10 原始输入，None 补 0）")
    lines.append("- 标签：未来中间价方向（|Δmid| > 0.5×spread，flat 剔除）")
    lines.append("")
    lines.append("| horizon | BTC OOS | ETH OOS | BTC→ETH | ETH→BTC |")
    lines.append("|---|---|---|---|---|")
    for h in HORIZONS:
        lines.append(
            f"| {h}ms | {results[('BTC','BTC',h)]:.4f} | {results[('ETH','ETH',h)]:.4f} | "
            f"{results[('BTC','ETH',h)]:.4f} | {results[('ETH','BTC',h)]:.4f} |"
        )
    lines.append("")
    for h in HORIZONS:
        lines.append(f"## SHAP 特征重要性（{h}ms）")
        lines.append("")
        lines.append("| 排名 | 特征 | BTC | ETH |")
        lines.append("|---|---|---|---|")
        btc_s = sorted(shaps[("BTC", h)].items(), key=lambda kv: -kv[1])
        eth_map = shaps[("ETH", h)]
        for i, (feat, v) in enumerate(btc_s[:15], 1):
            lines.append(f"| {i} | {feat} | {v:.4f} | {eth_map.get(feat, 0):.4f} |")
        # 排序稳定性：Spearman（手算，无 scipy）
        common = list(btc_s)
        r_btc = {f: i for i, (f, _) in enumerate(common)}
        r_eth = {f: i for i, (f, _) in enumerate(
            sorted(eth_map.items(), key=lambda kv: -kv[1]))}
        n = len(common)
        d2 = sum((r_btc[f] - r_eth[f]) ** 2 for f in r_btc)
        spearman = 1 - 6 * d2 / (n * (n * n - 1))
        lines.append("")
        lines.append(f"跨资产 SHAP 排序 Spearman 相关：**{spearman:.3f}**")
        lines.append("")
    report = "\n".join(lines)
    print()
    print(report)
    if out_path:
        with open(out_path, "w") as f:
            f.write(report + "\n")
        print(f"report written: {out_path}")


if __name__ == "__main__":
    main()
