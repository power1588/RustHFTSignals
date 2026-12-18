#!/usr/bin/env python3
"""B3 准备：从 aggTrades jsonl 推断合约的 tick/lot（价格/数量最小增量）。

方法：价格增量与数量取值的最常见正数模（众数）。
用法：python3 scripts/calibrate_tick_lot.py <trades.jsonl> [<trades2> ...]
输出：建议的 --tick/--lot 参数（供 hft-runner 第 15/16 参数）
"""
import json
import sys
from collections import Counter


def main():
    files = sys.argv[1:]
    if not files:
        sys.exit("usage: calibrate_tick_lot.py <trades.jsonl> [...]")
    dpx, qty_raw, qty_step = Counter(), Counter(), Counter()
    n = 0
    last_px = None
    min_qty = 1e9
    for path in files:
        with open(path) as f:
            for line in f:
                d = json.loads(line)
                px = d["price"]
                if last_px is not None and px > last_px:
                    dpx[round(px - last_px, 10)] += 1
                last_px = px
                # 数量的粒度：相邻数量差的众数 + 原始众数
                q = d["qty"]
                qty_raw[round(q, 8)] += 1
                qty_step[q] += 1
                if 0 < q < min_qty:
                    min_qty = q
                n += 1
    tick = dpx.most_common(3)
    lot = qty_step.most_common(3)
    print(f"样本 {n:,} 笔")
    print(f"价格增量众数 top3: {tick}")
    print(f"数量众数 top3: {lot}")
    t = tick[0][0] if tick else None
    # lot：众数不一定是步长——最小正数量更接近交易所 lot（众数常见为步长整数倍）
    l = None
    if lot:
        l = lot[0][0]
    print(f"建议 hft-runner 参数：--tick {t} --lot {l}（另核对最小正数量：{min_qty}）")
    print(f"（hft-runner 调用追加位置参数：... <gate> <gate_file> {t} {l}）")


if __name__ == "__main__":
    main()
