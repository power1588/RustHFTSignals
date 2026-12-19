#!/usr/bin/env python3
"""T12（Astra 测谎方式映射）：通道证词一致性/矛盾研究票。

通道划分（信息源 4 通道，状态族作条件层不出方向证词）：
  簿通道   = microprice_offset, obi_l5, top_imbalance, book_slow_ema, book_update_imbalance
  流通道   = taker_s, hawkes_flow, mlofi_l5, net_passive_z, trade_run, trade_sign_acf
  动量通道 = 过去 1s 收益符号（价格「证词」）
  状态层   = vpin, spread_z, trade_intensity_z（不定向，条件变量）

研究问题：
  R1 一致度对基础方向（microprice）命中率的条件分解；通道共识自身预测力
  R2 弃权臂（一致度 < 阈值弃权）的覆盖率/剩余命中率
  R3 反向臂（价格↔簿矛盾 → 顺簿反价格 = 假突破反打）命中率
  R4 状态臂：|一致度|（低=矛盾）与未来波动 / ER regime 的关系

用法：python3 scripts/consensus_study.py <panel.jsonl> <out.md>
"""
import json
import sys

import numpy as np

BOOK = ["microprice_offset", "obi_l5", "top_imbalance", "book_slow_ema", "book_update_imbalance"]
FLOW = ["taker_s", "hawkes_flow", "mlofi_l5", "net_passive_z", "trade_run", "trade_sign_acf"]
ALL_SIG = BOOK + FLOW + ["spread_z", "trade_intensity_z", "vwap_spread", "rv_jump_ratio",
                         "composite_alpha", "kyle_lambda", "amihud", "large_trade_reversal",
                         "impact_asymmetry", "vpin", "queue_race", "microprice_gated"]
HORIZONS = [1000, 5000]


def labels_for(ts, mid, spread, h):
    y = np.zeros(len(ts), np.int8)
    fut = np.searchsorted(ts, ts + h, side="left")
    valid = fut < len(ts)
    fm = np.where(valid, mid[np.clip(fut, 0, len(mid) - 1)], np.nan)
    dm = fm - mid
    thr = 0.5 * spread
    y[valid & (dm > thr)] = 1
    y[valid & (dm < -thr)] = -1
    return y


def main():
    panel_p, out_md = sys.argv[1], sys.argv[2]
    ts, mid, spread, cols = [], [], [], {k: [] for k in ALL_SIG}
    with open(panel_p) as f:
        for line in f:
            d = json.loads(line)
            sig = dict(zip(ALL_SIG, d["rust"][:len(ALL_SIG)]))
            for k in ALL_SIG:
                cols[k].append(0.0 if sig.get(k) is None else sig[k])
            ts.append(d["ts"])
            mid.append(d["mid"])
            spread.append(d["spread"])
    ts = np.array(ts, np.int64)
    mid = np.array(mid)
    spread = np.array(spread)
    n = len(ts)

    # 通道证词 = 通道内信号符号的均值 ∈ [−1,1]
    def chan(names):
        s = np.zeros(n)
        for k in names:
            s += np.sign(cols[k])
        return s / len(names)

    book_t = chan(BOOK)
    flow_t = chan(FLOW)
    # 动量证词 = 过去 1s 收益符号
    r1 = np.zeros(n)
    r1[4:] = (mid[4:] - mid[:-4]) / mid[:-4]
    mom_t = np.sign(r1)
    # 一致度 = 三通道证词和 / 3
    consensus = (book_t + flow_t + mom_t) / 3.0

    # 动量主基线：microprice 方向
    mp = cols["microprice_offset"]
    mp_dir = np.sign(mp)

    L = ["# T12：通道证词一致性与矛盾研究（Astra 测谎方式映射）", ""]
    L.append("- 通道：簿（5 信号）/ 流（6 信号）/ 动量（1s 收益）；一致度 = 三通道证词均值 ∈ [−1,1]")
    L.append("- 基础方向 = microprice 符号（最强源）；状态族作条件层")
    L.append("")
    for h in HORIZONS:
        y = labels_for(ts, mid, spread, h)
        lab = y != 0
        def hit(mask, direction):
            m = mask & lab & (direction != 0)
            if m.sum() < 100:
                return float("nan"), 0
            return float((y[m] == np.sign(direction[m])).mean()), int(m.sum())

        # R1a microprice 命中率按一致度分桶
        h_full, n_full = hit(np.ones(n, bool), mp_dir)
        same = (np.sign(consensus) == mp_dir) & (np.abs(consensus) >= 0.34)
        neutral = np.abs(consensus) < 0.34
        contra = (np.sign(consensus) != mp_dir) & (np.abs(consensus) >= 0.34) & (mp_dir != 0)
        h_same, n_same = hit(same, mp_dir)
        h_neu, n_neu = hit(neutral, mp_dir)
        h_con, n_con = hit(contra, mp_dir)
        # R1b 通道共识自身
        h_cons, n_cons = hit(np.ones(n, bool), consensus)
        L.append(f"## horizon {h//1000}s")
        L.append("")
        L.append(f"- **R1 基线**：microprice 全覆盖命中 {h_full:.3f}（n={n_full:,}）")
        L.append(f"- R1a 按一致度分桶（与 microprice 同向/中性/反向）：{h_same:.3f}（n={n_same:,}）/ {h_neu:.3f}（n={n_neu:,}）/ {h_con:.3f}（n={n_con:,}）")
        L.append(f"- R1b 通道共识自身方向命中：{h_cons:.3f}（n={n_cons:,}）")
        # R2 弃权臂
        for thr in (0.34, 0.67):
            keep = np.abs(consensus) >= thr
            h_ab, n_ab = hit(keep, mp_dir)
            L.append(f"- R2 弃权臂（|一致度|≥{thr:.2f}）：覆盖 {100*keep.mean():.0f}%，剩余命中 {h_ab:.3f}（n={n_ab:,}）")
        # R3 反向臂：价格↔簿矛盾 → 顺簿反价格
        contra_pb = (mom_t != 0) & (np.sign(book_t) != 0) & (mom_t == -np.sign(book_t))
        h_rev, n_rev = hit(contra_pb, book_t)
        # 对照：价格↔流矛盾
        contra_pf = (mom_t != 0) & (np.sign(flow_t) != 0) & (mom_t == -np.sign(flow_t))
        h_revf, n_revf = hit(contra_pf, flow_t)
        L.append(f"- R3 反向臂（价格↔簿矛盾，顺簿反价格）：命中 {h_rev:.3f}（n={n_rev:,}）")
        L.append(f"- R3 对照（价格↓流矛盾，顺流反价格）：命中 {h_revf:.3f}（n={n_revf:,}）")
        L.append("")

    # R4 状态臂：|一致度| vs 未来 60s |move| 与 ER regime
    fut60 = np.searchsorted(ts, ts + 60000, side="left")
    ok = fut60 < n
    move60 = np.abs(mid[np.clip(fut60, 0, n - 1)] - mid) / mid * 1e4
    # 尾随 ER（W=300s）
    W = 1200
    csum = np.concatenate([[0.0], np.cumsum(np.abs(np.diff(mid)))])
    idxr = np.arange(n)
    lo = np.clip(idxr - W, 0, n)
    path = csum[idxr] - csum[lo]
    drift = np.zeros(n)
    drift[W:] = mid[W:] - mid[:-W]
    er = np.where(path > 1e-9, np.abs(drift) / np.maximum(path, 1e-9), 0.0)
    trend = er >= 0.3
    m_cons = np.abs(consensus)
    L.append("## R4 状态臂（60s |位移| 与 ER regime 的条件）")
    L.append("")
    L.append(f"- |一致度| 与未来 60s |位移| 的相关（Spearman 近似）：{np.corrcoef(m_cons[ok], move60[ok])[0,1]:+.3f}")
    L.append(f"- 矛盾态（|一致度|<0.34）未来 60s |位移|：{move60[ok & (m_cons<0.34)].mean():.2f}bp vs 一致态（≥0.67）：{move60[ok & (m_cons>=0.67)].mean():.2f}bp")
    L.append(f"- 趋势态（ER≥0.3）平均 |一致度|：{m_cons[trend].mean():.3f} vs 震荡态：{m_cons[~trend].mean():.3f}")
    L.append("")
    L.append("## 口径警示")
    L.append("- 单日数据；一致度分桶阈值（0.34/0.67 = 1/3、2/3）为先验设定未调参；")
    L.append("- 状态族（vpin/spread_z/强度）未参与证词（不定向），留作下一步条件层；")
    L.append("- R3 反向臂的 n 较小，仅方向性参考")
    with open(out_md, "w") as f:
        f.write("\n".join(L) + "\n")
    print("\n".join(L[:20]))
    print("report written:", out_md)


if __name__ == "__main__":
    main()
