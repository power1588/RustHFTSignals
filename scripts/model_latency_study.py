#!/usr/bin/env python3
"""T3-4 模型时延预算研究：AUC vs 训练/推理耗时权衡（高频适配性）。

背景：决策网格 250ms、主 horizon 1s——推理必须在单网格步内完成（预算 ≤~50ms 含特征与 IPC），
训练需在滚动窗口内可重训（小时级可接受，日级更佳）。

候选：
- CatBoost 600×6（当前基线）
- CatBoost 200×4 / 100×4 / 60×4（减配梯度树）
- 纯 numpy 逻辑回归（GD，标准化特征）——微秒级推理

输出：OOS AUC（秩 AUC）、训练耗时、单行推理 p50/p99、批量吞吐。
用法：python3 scripts/model_latency_study.py <btc_panel> <eth_panel> <out.md>
"""
import json
import sys
import time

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
TRAIN_FRAC = 0.7


def load_panel(path):
    rows, mids, spreads, tss = [], [], [], []
    with open(path) as f:
        for line in f:
            d = json.loads(line)
            sig = dict(zip(SIGNALS, d["rust"]))
            feats = [0.0 if sig[k] is None else sig[k] for k in SIGNALS]
            feats += [float(d[k]) for k in RAWS]
            rows.append(feats)
            mids.append(d["mid"])
            spreads.append(d["spread"])
            tss.append(d["ts"])
    return (np.array(tss, dtype=np.int64), np.array(mids, dtype=np.float64),
            np.array(spreads, dtype=np.float64), np.array(rows, dtype=np.float64))


def labels_for(ts, mid, spread, horizon):
    y = np.zeros(len(ts), dtype=np.int8)
    fut_pos = np.searchsorted(ts, ts + horizon, side="left")
    valid = fut_pos < len(ts)
    fut_mid = np.where(valid, mid[np.clip(fut_pos, 0, len(ts) - 1)], np.nan)
    diff = fut_mid - mid
    thr = 0.5 * spread
    y[valid & (diff > thr)] = 1
    y[valid & (diff < -thr)] = -1
    return y


def rank_auc(y, p):
    """手算秩 AUC（与 alpha_research.py 同法）。"""
    order = np.argsort(p)
    ranks = np.empty(len(p))
    ranks[order] = np.arange(1, len(p) + 1)
    pos = y == 1
    n_pos, n_neg = pos.sum(), (~pos).sum()
    if n_pos == 0 or n_neg == 0:
        return float("nan")
    return (ranks[pos].sum() - n_pos * (n_pos + 1) / 2) / (n_pos * n_neg)


def time_predict(model, X, n=2000):
    """单行推理延迟（逐行调用，模拟实时逐笔决策）。"""
    rng = np.random.default_rng(7)
    idx = rng.integers(0, len(X), n)
    samples = [X[i:i + 1] for i in idx]
    # 预热
    for s in samples[:20]:
        model(s)
    times = []
    for s in samples:
        t0 = time.perf_counter_ns()
        model(s)
        times.append(time.perf_counter_ns() - t0)
    times = np.array(times) / 1e6  # ms
    return float(np.percentile(times, 50)), float(np.percentile(times, 99))


class NumpyLogit:
    """标准化 + L2 逻辑回归（全批量 GD，足够收敛即可）。"""

    def __init__(self, lr=0.5, epochs=400, l2=1e-3):
        self.lr, self.epochs, self.l2 = lr, epochs, l2
        self.w = None
        self.b = 0.0
        self.mu = None
        self.sd = None

    def fit(self, X, y, t0=None):
        self.mu = X.mean(0)
        self.sd = X.std(0) + 1e-9
        Z = np.clip((X - self.mu) / self.sd, -8.0, 8.0)  # 截断防极端特征值
        n, d = Z.shape
        self.w = np.zeros(d)
        self.b = 0.0
        # einsum 而非 @：绕开 BLAS（macOS Accelerate）在 denormal 输入上的
        # 假性 divide-by-zero 警告（实测良性，但需 -W error 干净通过）
        for _ in range(self.epochs):
            p = _sigmoid(np.einsum("ij,j->i", Z, self.w) + self.b)
            g = np.einsum("ij,i->j", Z, p - y) / n
            self.w -= self.lr * (g + self.l2 * self.w)
            self.b -= self.lr * (p - y).mean()
        assert np.isfinite(self.w).all() and np.isfinite(self.b), "logit fit 未收敛（权重非有限）"
        return self

    def predict_proba_row(self, row):
        z = np.clip(np.einsum("j,j->", np.clip((row - self.mu) / self.sd, -8.0, 8.0), self.w) + self.b, -30.0, 30.0)
        return _sigmoid(z)

    def predict_proba_batch(self, X):
        Z = np.clip((X - self.mu) / self.sd, -8.0, 8.0)
        return _sigmoid(np.clip(np.einsum("ij,j->i", Z, self.w) + self.b, -30.0, 30.0))


def _sigmoid(z):
    """数值稳定 sigmoid。"""
    out = np.empty_like(z, dtype=np.float64)
    pos = z >= 0
    out[pos] = 1.0 / (1.0 + np.exp(-z[pos]))
    ez = np.exp(z[~pos])
    out[~pos] = ez / (1.0 + ez)
    return out


def main():
    btc_p, eth_p, out_md = sys.argv[1], sys.argv[2], sys.argv[3]
    H = 1000
    ts, mid, sp, X = load_panel(btc_p)
    y = labels_for(ts, mid, sp, H)
    m = y != 0
    Xm, ym = X[m], (y[m] == 1).astype(int)
    n_tr = int(len(ym) * TRAIN_FRAC)
    Xtr, ytr, Xte, yte = Xm[:n_tr], ym[:n_tr], Xm[n_tr:], ym[n_tr:]

    # ETH 迁移
    ts_e, mid_e, sp_e, Xe = load_panel(eth_p)
    ye = labels_for(ts_e, mid_e, sp_e, H)
    me = ye != 0
    k = int(me.sum() * TRAIN_FRAC)
    Xe_oos, ye_oos = Xe[me][k:], (ye[me][k:] == 1).astype(int)

    results = []

    def run_catboost(iters, depth):
        t0 = time.time()
        mdl = CatBoostClassifier(
            iterations=iters, depth=depth, learning_rate=0.05,
            loss_function="Logloss", random_seed=7, verbose=False, thread_count=4,
        )
        mdl.fit(Pool(Xtr, ytr))
        t_train = time.time() - t0

        def f(row):
            return mdl.predict_proba(row)[0, 1]
        p50, p99 = time_predict(f, Xte)
        p_oos = mdl.predict_proba(Xte)[:, 1]
        p_tr = mdl.predict_proba(Xe_oos)[:, 1]
        return dict(name=f"CatBoost {iters}×{depth}", t_train=t_train,
                    auc=rank_auc(yte, p_oos), auc_transfer=rank_auc(ye_oos, p_tr),
                    p50=p50, p99=p99,
                    thr_pt=(Xte.shape[1]))

    for iters, depth in [(600, 6), (300, 6), (200, 4), (100, 4), (60, 4)]:
        results.append(run_catboost(iters, depth))
        r = results[-1]
        print(f"{r['name']:18s} train={r['t_train']:6.1f}s  AUC={r['auc']:.4f}  迁移={r['auc_transfer']:.4f}  p50={r['p50']*1000:.0f}µs  p99={r['p99']*1000:.0f}µs")

    # numpy 逻辑回归
    t0 = time.time()
    logit = NumpyLogit().fit(Xtr, ytr)
    t_train = time.time() - t0

    def g(row):
        return float(logit.predict_proba_row(row[0]))
    p50, p99 = time_predict(g, Xte)
    p_oos = logit.predict_proba_batch(Xte)
    p_tr = logit.predict_proba_batch(Xe_oos)
    results.append(dict(name="Logistic(numpy)", t_train=t_train,
                        auc=rank_auc(yte, p_oos), auc_transfer=rank_auc(ye_oos, p_tr),
                        p50=p50, p99=p99, thr_pt=Xte.shape[1]))
    r = results[-1]
    print(f"{r['name']:18s} train={r['t_train']:6.1f}s  AUC={r['auc']:.4f}  迁移={r['auc_transfer']:.4f}  p50={r['p50']*1000:.0f}µs  p99={r['p99']*1000:.0f}µs")

    # 批量吞吐（CatBoost 600×6 与 logit）
    t0 = time.time()
    mdl600 = CatBoostClassifier(
        iterations=600, depth=6, learning_rate=0.05,
        loss_function="Logloss", random_seed=7, verbose=False, thread_count=4,
    )
    mdl600.fit(Pool(Xtr, ytr))
    mdl600.predict_proba(Xte)
    t_batch = time.time() - t0
    t0 = time.time()
    logit.predict_proba_batch(Xte)
    t_logit_batch = time.time() - t0

    lines = ["# T3-4 模型时延预算研究（AUC vs 训练/推理耗时）", ""]
    lines.append(f"- 数据：24h BTC 面板（{len(X)} 行，{Xte.shape[1]} 特征），1s horizon，70/30 时间切分；迁移 = BTC 模型 → ETH OOS")
    lines.append("- 预算口径：决策网格 250ms；单行推理含 Python 调用开销（IPC/部署开销另计）")
    lines.append("")
    lines.append("| 模型 | 训练耗时 | OOS AUC | ETH 迁移 AUC | 单行推理 p50 | p99 |")
    lines.append("|---|---|---|---|---|---|")
    for r in results:
        lines.append(f"| {r['name']} | {r['t_train']:.1f}s | {r['auc']:.4f} | {r['auc_transfer']:.4f} | {r['p50']*1000:.0f}µs | {r['p99']*1000:.0f}µs |")
    lines.append("")
    lines.append(f"- 批量吞吐（{len(Xte)} 行）：CatBoost 600×6 含训练 {t_batch:.1f}s；logit 推理 {t_logit_batch:.2f}s（{(len(Xte)/t_logit_batch/1000):.0f}k 行/s）")
    lines.append("- 特征层：Rust Signal trait 增量更新为 µs 级/行（factor_dump 的分钟级耗时由 JSON 解析/IO 主导，非计算）")
    with open(out_md, "w") as f:
        f.write("\n".join(lines) + "\n")
    print("report written:", out_md)


if __name__ == "__main__":
    main()
