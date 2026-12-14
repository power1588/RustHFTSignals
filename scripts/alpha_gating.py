#!/usr/bin/env python3
"""T3 概率阈值门控分析：把 CatBoost AUC 转成「选择性交易」信号。

- 训练：BTC 面板前 70%（1s/5s 两套模型），OOS = 后 30%
- 门控表：按置信度 |p−0.5| ≥ margin 门控，报 覆盖率 / 命中率（labeled 行）
  覆盖 BTC OOS 与 ETH 迁移（BTC 模型 → ETH 后 30%）
- 信号导出：BTC OOS 全行 (ts, prob) → hft-runner 信号模式消费
用法：
  python3 scripts/alpha_gating.py <btc_panel> <eth_panel> <out.md> [signal_out.jsonl]
"""
import json
import sys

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
TRAIN_FRAC = 0.7
MARGINS = [0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.35, 0.40]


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
    y = np.zeros(len(ts), dtype=np.int8)
    targets = ts + horizon
    fut_pos = np.searchsorted(ts, targets, side="left")
    valid = fut_pos < len(ts)
    fut_mid = np.where(valid, mid[np.clip(fut_pos, 0, len(ts) - 1)], np.nan)
    diff = fut_mid - mid
    thr = 0.5 * spread
    y[valid & (diff > thr)] = 1
    y[valid & (diff < -thr)] = -1
    return y


def main():
    btc_path, eth_path, out_md = sys.argv[1], sys.argv[2], sys.argv[3]
    signal_out = sys.argv[4] if len(sys.argv) > 4 else None

    panels = {}
    for name, path in [("BTC", btc_path), ("ETH", eth_path)]:
        ts, mid, spread, X = load_panel(path)
        n_tr = int(len(ts) * TRAIN_FRAC)
        panels[name] = (ts, mid, spread, X, n_tr)
        print(f"{name}: {len(ts)} rows (train {n_tr})")

    lines = ["# T3 概率阈值门控分析", ""]
    lines.append("- 模型：CatBoost（BTC 前 70% 训练）；OOS = BTC 后 30%；迁移 = BTC 模型 → ETH 后 30%")
    lines.append("- 门控：|p−0.5| ≥ margin 才交易；命中率按 labeled（|Δmid|>0.5×spread）行计")
    lines.append("")

    probs_store = {}
    for h in (1000, 5000):
        ts_b, mid_b, sp_b, X_b, n_b = panels["BTC"]
        y_b = labels_for(ts_b, mid_b, sp_b, h)
        m_b = y_b != 0
        Xb, yb = X_b[m_b], (y_b[m_b] == 1).astype(int)
        nb_tr = int(len(yb) * TRAIN_FRAC)
        model = CatBoostClassifier(
            iterations=600, depth=6, learning_rate=0.05,
            loss_function="Logloss", random_seed=7, verbose=False, thread_count=4,
        )
        model.fit(Pool(Xb[:nb_tr], yb[:nb_tr]))

        for name in ("BTC", "ETH"):
            ts, mid, sp, X, n_all = panels[name]
            y = labels_for(ts, mid, sp, h)
            m = y != 0
            Xo, yo, tso = X[m][int(m.sum() * TRAIN_FRAC):], y[m][int(m.sum() * TRAIN_FRAC):], ts[m][int(m.sum() * TRAIN_FRAC):]
            # 注意：labeled 行的 70% 切分 ≈ 全行 70%（时间对齐）
            p = model.predict_proba(Xo)[:, 1]
            tag = "OOS" if name == "BTC" else "迁移"
            probs_store[(name, h)] = (tso, p, yo)
            lines.append(f"## {h}ms · {name} {tag}（n={len(yo)}）")
            lines.append("")
            lines.append("| margin | 交易阈值 | 覆盖率 | 命中率 | 交易数 |")
            lines.append("|---|---|---|---|---|")
            for mg in MARGINS:
                pred = np.where(p >= 0.5 + mg, 1, np.where(p <= 0.5 - mg, -1, 0))
                traded = pred != 0
                if traded.sum() == 0:
                    lines.append(f"| {mg:.2f} | p≥{0.5+mg:.2f} | 0% | - | 0 |")
                    continue
                hits = (pred[traded] == yo[traded]).sum()
                cov = traded.mean()
                hit = hits / traded.sum()
                lines.append(f"| {mg:.2f} | p≥{0.5+mg:.2f} | {100*cov:.1f}% | {100*hit:.1f}% | {traded.sum()} |")
            lines.append("")

    with open(out_md, "w") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))

    # 信号导出：BTC OOS 全行（1s 模型，含 flat 行——执行层自行门控）
    if signal_out:
        ts_b, mid_b, sp_b, X_b, n_b = panels["BTC"]
        y_b = labels_for(ts_b, mid_b, sp_b, 1000)
        m_b = y_b != 0
        Xb, yb = X_b[m_b], (y_b[m_b] == 1).astype(int)
        nb_tr = int(len(yb) * TRAIN_FRAC)
        model = CatBoostClassifier(
            iterations=600, depth=6, learning_rate=0.05,
            loss_function="Logloss", random_seed=7, verbose=False, thread_count=4,
        )
        model.fit(Pool(Xb[:nb_tr], yb[:nb_tr]))
        # OOS 全行（含 flat）：用全行矩阵的 70% 之后部分
        p_all = model.predict_proba(X_b[n_b:])[:, 1]
        with open(signal_out, "w") as f:
            for t, pv in zip(ts_b[n_b:], p_all):
                f.write(json.dumps({"ts": int(t), "prob": round(float(pv), 6)}) + "\n")
        print(f"signal file written: {signal_out} ({len(p_all)} rows, OOS 全行)")


if __name__ == "__main__":
    main()
