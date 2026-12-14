#!/usr/bin/env python3
"""数值交叉校验：用独立 Python 实现复算 factor_dump.rs 导出的因子值。

校验对象（公式级，输入为 Rust 网格行导出字段）：
  microprice_offset  = (I*ask + (1-I)*bid - mid) / (0.5*spread),  I = bq/(bq+aq)
  obi_l5             = (Σbid_qty[0:5] - Σask_qty[0:5]) / 总量
  taker_s            = (buy_vol_s - sell_vol_s) / (buy_vol_s + sell_vol_s)
  vwap_spread        = (buy_notional_s/buy_vol_s - sell_notional_s/sell_vol_s) / spread
  queue_race         = 2*(2/pi*atan(bq/aq)) - 1

用法：
  python3 scripts/factor_crosscheck.py <dump.jsonl>
"""
import json
import math
import sys

TOL = 1e-9


def main():
    path = sys.argv[1]
    n = 0
    fails = []
    for line in open(path):
        d = json.loads(line)
        r = d["rust"]
        n += 1

        # microprice offset
        i = d["bid_qty"] / (d["bid_qty"] + d["ask_qty"])
        micro = i * d["ask"] + (1 - i) * d["bid"]
        mid = (d["bid"] + d["ask"]) / 2.0
        half = max((d["ask"] - d["bid"]) * 0.5, 1e-9)
        v = (micro - mid) / half
        if r["microprice_offset"] is None or abs(v - r["microprice_offset"]) > TOL:
            fails.append(("microprice", d["ts"], v, r["microprice_offset"]))

        # obi_l5
        bq = sum(q for _, q in d["depth_bids"][:5])
        aq = sum(q for _, q in d["depth_asks"][:5])
        tot = bq + aq
        if tot > 0:
            v = (bq - aq) / tot
            if r["obi_l5"] is None or abs(v - r["obi_l5"]) > TOL:
                fails.append(("obi_l5", d["ts"], v, r["obi_l5"]))

        # taker imbalance (short window)——与 Rust 同语义：总量低于 1e-9 下限时无值
        tot = d["buy_vol_s"] + d["sell_vol_s"]
        if tot >= 1e-9:
            v = (d["buy_vol_s"] - d["sell_vol_s"]) / tot
            if r["taker_s"] is None or abs(v - r["taker_s"]) > TOL:
                fails.append(("taker", d["ts"], v, r["taker_s"]))
        elif r["taker_s"] is not None:
            fails.append(("taker-guard", d["ts"], None, r["taker_s"]))

        # vwap spread——与 Rust 同语义：任一侧量低于 1e-9 时无值
        if d["buy_vol_s"] >= 1e-9 and d["sell_vol_s"] >= 1e-9 and d["spread"] > 0:
            v = (d["buy_notional_s"] / d["buy_vol_s"]
                 - d["sell_notional_s"] / d["sell_vol_s"]) / max(d["spread"], 1e-9)
            if r["vwap_spread"] is None or abs(v - r["vwap_spread"]) > TOL:
                fails.append(("vwap", d["ts"], v, r["vwap_spread"]))
        elif r["vwap_spread"] is not None:
            fails.append(("vwap-guard", d["ts"], None, r["vwap_spread"]))

        # queue race probability (centered)
        v = 2.0 * (2.0 / math.pi * math.atan(d["bid_qty"] / d["ask_qty"])) - 1.0
        if r["queue_race"] is None or abs(v - r["queue_race"]) > TOL:
            fails.append(("queue_race", d["ts"], v, r["queue_race"]))

    print(f"交叉校验: {n} 个采样行，公式级比对容差 {TOL}")
    if fails:
        print(f"失败 {len(fails)} 项:")
        for name, ts, py, rs in fails[:10]:
            print(f"  {name} @ts={ts}: python={py} rust={rs}")
        sys.exit(1)
    print("全部一致：Rust 因子计算与独立 Python 实现逐值吻合")


if __name__ == "__main__":
    main()
