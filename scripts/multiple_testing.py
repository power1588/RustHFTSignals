#!/usr/bin/env python3
"""C3: 多重检验校正（Romano-Wolf bootstrap max-stat，null=标签循环平移）。

动机（Aperiodic 论文）：17 信号 × 4 horizon = 68 个命中检验，未校正 naive t
膨胀 ~3 倍（假阳性家族风险）。

方法（null 施加式）：
- 每 test = 信号 s 在 horizon h 的符号交易命中率 t（二项）
- null 分布：对标签序列做随机大偏移循环平移（offset ≥ 2h，破坏信号-标签
  对齐 = 施加零假设；保留标签序列的日内自相关结构；同一平移作用于全部
  horizon 与检验 = 保持家族相关结构）——B 次取 max|t|
- 单步临界值 = max|t| 的 (1−α) 分位；step-down 的保守特例

前版教训（已废弃）：对「信号+标签联合重采样」不构成 null——真实预测力
(t≈233) 被保留进临界值，得到 0 幸存的错误结论。

用法：python3 scripts/multiple_testing.py <panel.jsonl> <out.md> [B=500]
"""
import json
import sys

import numpy as np

SIGNALS = [
    "microprice_offset", "obi_l5", "taker_s", "vwap_spread", "queue_race",
    "mlofi_l5", "net_passive_z", "microprice_gated", "spread_z", "trade_intensity_z",
    "trade_sign_acf", "rv_jump_ratio", "book_update_imbalance", "composite_alpha",
    "hawkes_flow", "vpin", "top_imbalance",
]
HORIZONS = [100, 500, 1000, 5000]
ALPHA = 0.05
MIN_OFFSET_ROWS = 28800  # ≥2h（破坏局部对齐）


def t_of(mask, hit):
    n = int(mask.sum())
    if n < 100:
        return 0.0
    p = hit[mask].mean()
    return (p - 0.5) / np.sqrt(0.25 / n)


def main():
    panel_p, out_md = sys.argv[1], sys.argv[2]
    B = int(sys.argv[3]) if len(sys.argv) > 3 else 500

    ts, mid, spread, X = [], [], [], []
    with open(panel_p) as f:
        for line in f:
            d = json.loads(line)
            sig = dict(zip(SIGNALS, d["rust"]))
            X.append([0.0 if sig[k] is None else sig[k] for k in SIGNALS])
            ts.append(d["ts"])
            mid.append(d["mid"])
            spread.append(d["spread"])
    ts = np.array(ts, np.int64)
    mid = np.array(mid)
    spread = np.array(spread)
    X = np.array(X)
    n = len(ts)
    print(f"panel: {n} rows × {len(SIGNALS)} signals")

    labels = {}
    for h in HORIZONS:
        fut = np.searchsorted(ts, ts + h, side="left")
        valid = fut < n
        fm = np.where(valid, mid[np.clip(fut, 0, n - 1)], np.nan)
        dm = fm - mid
        thr = 0.5 * spread
        y = np.zeros(n, np.int8)
        y[valid & (dm > thr)] = 1
        y[valid & (dm < -thr)] = -1
        labels[h] = y

    tests = [(s, h) for h in HORIZONS for s in SIGNALS]
    T = len(tests)
    # 预计算每 test 的交易掩码与命中（原始）
    masks = np.zeros((T, n), dtype=bool)
    hit_rate = np.zeros(T)
    t_orig = np.zeros(T)
    for k, (s, h) in enumerate(tests):
        sv = X[:, SIGNALS.index(s)]
        lab = labels[h]
        m = (sv != 0) & (lab != 0)
        hit = (np.sign(sv) == lab) & m
        masks[k] = (sv != 0)  # 交易掩码（null 下与标签无关的部分）
        t_orig[k] = t_of(m, hit)

    # 平移后的命中需重算：命中 = sign(sv) == shifted_label & sv != 0
    # 预存每 test 的 sign(sv)（稀疏：仅交易行有意义）
    sgn = np.zeros((T, n), dtype=np.int8)
    for k, (s, h) in enumerate(tests):
        sv = X[:, SIGNALS.index(s)]
        sgn[k] = np.sign(sv).astype(np.int8)

    rng = np.random.default_rng(7)
    max_t = np.zeros(B)
    for b in range(B):
        off = int(rng.integers(MIN_OFFSET_ROWS, n - MIN_OFFSET_ROWS))
        mx = 0.0
        for h_i, h in enumerate(HORIZONS):
            lab_s = np.roll(labels[h], off)  # 平移标签（各 horizon 独立平移也行；共 offset）
            lab_s = lab_s.astype(np.int8)
            for k, (s, hh) in enumerate(tests):
                if hh != h:
                    continue
                m = masks[k] & (lab_s != 0)
                hit = (sgn[k] == lab_s) & m
                v = t_of(m, hit)
                if abs(v) > mx:
                    mx = abs(v)
        max_t[b] = mx
    crit = float(np.quantile(max_t, 1 - ALPHA))

    naive = int((np.abs(t_orig) > 1.96).sum())
    survivors = [k for k in range(T) if abs(t_orig[k]) > crit]

    lines = ["# C3: 多重检验校正（Romano-Wolf max-stat，null=标签循环平移）", ""]
    lines.append(f"- 面板：{n:,} 行 × {len(SIGNALS)} 信号 × {len(HORIZONS)} horizon = **{T} 个检验**")
    lines.append(f"- null：标签循环平移（offset ≥2h），B={B}，α={ALPHA}；同一 offset 作用全检验（保持家族相关）")
    lines.append(f"- 家族临界值 = **{crit:.2f}**（naive 临界值 1.96，膨胀 {crit / 1.96:.1f}×）")
    lines.append("")
    lines.append(f"## 结果：naive |t|>1.96 计 **{naive}** 个；RW 校正后存活 **{len(survivors)}** 个")
    lines.append("")
    lines.append("存活检验（按 |t| 降序）：")
    lines.append("| 信号 | horizon | t |")
    lines.append("|---|---|---|")
    for k in sorted(survivors, key=lambda k: -abs(t_orig[k])):
        lines.append(f"| {tests[k][0]} | {tests[k][1]}ms | {t_orig[k]:+.1f} |")
    lines.append("")
    lines.append("未存活的 top-10：")
    lines.append("| 信号 | horizon | t |")
    lines.append("|---|---|---|")
    cnt = 0
    for k in sorted(range(T), key=lambda k: -abs(t_orig[k])):
        if k in survivors:
            continue
        lines.append(f"| {tests[k][0]} | {tests[k][1]}ms | {t_orig[k]:+.1f} |")
        cnt += 1
        if cnt >= 10:
            break
    lines.append("")
    lines.append("- 方法学记录：前版「联合重采样」不构成 null（保留真实预测力→临界值≈t 本身→0 幸存的假结论），已废弃；本版标签平移才是正确施加零假设")
    with open(out_md, "w") as f:
        f.write("\n".join(lines) + "\n")
    print(f"crit={crit:.2f} | naive {naive} -> RW survivors {len(survivors)}")
    print("report written:", out_md)


if __name__ == "__main__":
    main()
