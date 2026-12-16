#!/usr/bin/env python3
"""复盘汇总计算：费后经济指标 + 毛利密度天花板。

数据源：既有回测 CSV（/tmp/ml_*）与 24h 面板。
输出：docs/quality_reports/2026-12-16_retrospective_metrics.md
"""
import csv
import json

import numpy as np


def run_econ(path, label):
    rows = list(csv.reader(open(path)))
    last = rows[-1]
    bal, pos, fee = float(last[1]), float(last[2]), float(last[3])
    trades, price = int(float(last[6])), float(last[7])
    gross = bal + pos * price
    net = gross - fee
    n_rt = trades / 2.0
    rt_notional = 0.001 * price  # 每回合一侧名义（qty 0.001 BTC）
    gross_bp_side = gross / (trades * rt_notional) * 1e4 if trades else float("nan")
    fee_bp_side = fee / (trades * rt_notional) * 1e4 if trades else float("nan")
    return {
        "label": label, "gross": gross, "fee": fee, "net": net, "trades": trades,
        "gross_bp_side": gross_bp_side, "fee_bp_side": fee_bp_side,
    }


def main():
    runs = [
        ("/tmp/ml_sz_0.20_fixed/microprice_taker0.csv", "taker 7.5bps gate0.20（基线）"),
        ("/tmp/ml_real_0.40/microprice_taker0.csv", "taker 7.5bps gate0.40（高置信）"),
        ("/tmp/ml_takerfee0/microprice_taker0.csv", "taker 0 gate0.20（零费对照）"),
        ("/tmp/ml_maker_0.0/microprice_taker0.csv", "maker 0 真时延（30~130s）"),
        ("/tmp/ml_maker_0.00075/microprice_taker0.csv", "maker 7.5bps 真时延"),
        ("/tmp/ml_maker_fast_0.0/microprice_taker0.csv", "maker 0 低时延（100ms）"),
        ("/tmp/ml_maker_fast_0.00075/microprice_taker0.csv", "maker 7.5bps 低时延"),
    ]
    out = ["# 复盘经济指标（OOS 7.2h，0.001 BTC/单，仓位上限 0.01）", "",
           "净收益 = 毛利 − 费用；bp/side = 金额 / (成交数×单笔一侧名义)", "",
           "| 配置 | 毛利 | 费用 | 净收益 | 成交数 | 毛利 bp/边 | 费用 bp/边 |",
           "|---|---|---|---|---|---|---|"]
    print("| 配置 | 毛利 | 费用 | 净 | 毛bp/边 |")
    for path, label in runs:
        try:
            r = run_econ(path, label)
        except FileNotFoundError:
            print("缺失:", label)
            continue
        out.append(f"| {label} | {r['gross']:+.2f} | {r['fee']:.1f} | **{r['net']:+.2f}** | "
                   f"{r['trades']:,} | {r['gross_bp_side']:+.2f} | {r['fee_bp_side']:.2f} |")
        print(f"{label:28s} 毛利{r['gross']:+9.2f} 费{r['fee']:7.1f} 净{r['net']:+10.2f} "
              f"毛bp/边{r['gross_bp_side']:+.2f}")

    # 毛利天花板：1s/5s mid 移动分布（理论上限——完美预测的 1s taker 回合毛利）
    for name, path in [("BTC", "/tmp/panel_btc_24h.jsonl"), ("ETH", "/tmp/panel_eth_24h.jsonl")]:
        ts, mid = [], []
        with open(path) as f:
            for line in f:
                d = json.loads(line)
                ts.append(d["ts"])
                mid.append(d["mid"])
        ts = np.array(ts, np.int64)
        mid = np.array(mid)
        out.append("")
        out.append(f"## {name} 毛利天花板（mid 移动分布，网格 250ms）")
        out.append("")
        out.append("| horizon | p50 | p75 | p90 | p99 | 均值 |")
        out.append("|---|---|---|---|---|---|")
        for h_ms in (1000, 5000):
            fut = np.searchsorted(ts, ts + h_ms, side="left")
            valid = fut < len(ts)
            dm = np.abs(mid[np.clip(fut, 0, len(ts) - 1)] - mid)[valid]
            bp = dm / mid[valid] * 1e4
            q = np.percentile(bp, [50, 75, 90, 99])
            out.append(f"| {h_ms}ms | {q[0]:.2f}bp | {q[1]:.2f}bp | {q[2]:.2f}bp | {q[3]:.2f}bp | {bp.mean():.2f}bp |")
            print(f"{name} {h_ms}ms |Δ|: p50 {q[0]:.2f}bp 均值 {bp.mean():.2f}bp p99 {q[3]:.2f}bp")

    with open("docs/quality_reports/2026-12-16_retrospective_metrics.md", "w") as f:
        f.write("\n".join(out) + "\n")
    print("written: docs/quality_reports/2026-12-16_retrospective_metrics.md")


if __name__ == "__main__":
    main()
