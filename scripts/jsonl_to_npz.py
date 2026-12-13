#!/usr/bin/env python3
"""JSONL 采集数据 → hftbacktest(Rust) npz 数据格式转换器（P2-9）。

用法：
  python3 scripts/jsonl_to_npz.py --prefix data/hbt_1h data/BTCUSDT_499205.jsonl

产出（npz 内成员名均为 "data"，符合 read_npz_file(file, "data")）：
  <prefix>_feed.npz  喂价事件（每行 ev 同时带 EXCH|LOCAL，双侧处理器各按
                     exch_ts / local_ts 消费；时间单位纳秒）
  <prefix>_snap.npz  初始深度快照（首个 depth20/depth5000rest 行）

事件映射：
  diff depth (b/a)  → DEPTH_EVENT|BUY/SELL  （qty=0 即删档，框架原生支持）
  depth20 快照      → DEPTH_SNAPSHOT_EVENT|BUY/SELL（快照无 E，exch_ts 以
                      快照接收时刻减 FEED_LATENCY_NS 近似）
  aggTrade          → TRADE_EVENT|BUY/SELL（m=false 主动买 → BUY）
  bookTicker        → 跳过（信息被 diff 流覆盖）
"""
import argparse
import json

import numpy as np

BUY = 1 << 29
SELL = 1 << 28
DEPTH = 1
TRADE = 2
SNAP = 4
EXCH = 1 << 31
LOCAL = 1 << 30

# 快照流没有 E 字段：交易所时刻 ≈ 接收时刻 − 喂价延迟（默认 250ms，可调）
FEED_LATENCY_NS = 250_000_000

DTYPE = np.dtype(
    [
        ("ev", "<u8"),
        ("exch_ts", "<i8"),
        ("local_ts", "<i8"),
        ("px", "<f8"),
        ("qty", "<f8"),
        ("order_id", "<u8"),
        ("ival", "<i8"),
        ("fval", "<f8"),
    ]
)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--prefix", required=True, help="输出前缀（生成 _feed.npz/_snap.npz）")
    ap.add_argument(
        "--assume-feed-latency-ms",
        type=int,
        default=None,
        help="对照模式：把所有喂价延迟改写为该值（模拟低延迟接入）",
    )
    ap.add_argument("inputs", nargs="+", help="采集 JSONL 文件（按时间序）")
    args = ap.parse_args()

    feed = []
    snap = []
    snap_done = False
    n_lines = 0
    n_skip = 0
    # 快照行无 E 字段：用邻近 E 事件实测滞后（recvTs − E）滚动估计其交易所时刻
    last_lag_ns = FEED_LATENCY_NS

    for path in args.inputs:
        with open(path) as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                n_lines += 1
                v = json.loads(line)
                recv_ns = v["recvTs"] * 1_000_000
                stream = v.get("stream", "")
                d = v.get("data", {})
                if stream.endswith("@bookTicker"):
                    n_skip += 1
                    continue
                if "@depth@" in stream:
                    e_ns = d.get("E", v["recvTs"]) * 1_000_000
                    last_lag_ns = recv_ns - e_ns
                    for p, q in d.get("b", []):
                        feed.append((EXCH | LOCAL | BUY | DEPTH, e_ns, recv_ns, float(p), float(q)))
                    for p, q in d.get("a", []):
                        feed.append((EXCH | LOCAL | SELL | DEPTH, e_ns, recv_ns, float(p), float(q)))
                elif "@depth" in stream:
                    if not snap_done:
                        for p, q in d.get("bids", []):
                            snap.append((EXCH | LOCAL | BUY | SNAP, 0, 0, float(p), float(q)))
                        for p, q in d.get("asks", []):
                            snap.append((EXCH | LOCAL | SELL | SNAP, 0, 0, float(p), float(q)))
                        snap_done = True
                    else:
                        # 快照的交易所时刻 = 接收时刻 − 邻近实测滞后
                        e_ns = recv_ns - last_lag_ns
                        for p, q in d.get("bids", []):
                            feed.append((EXCH | LOCAL | BUY | SNAP, e_ns, recv_ns, float(p), float(q)))
                        for p, q in d.get("asks", []):
                            feed.append((EXCH | LOCAL | SELL | SNAP, e_ns, recv_ns, float(p), float(q)))
                elif stream.endswith("@aggTrade") or stream.endswith("@trade"):
                    e_ns = d.get("E", v["recvTs"]) * 1_000_000
                    last_lag_ns = recv_ns - e_ns
                    ev = (EXCH | LOCAL | BUY | TRADE) if not d.get("m") else (EXCH | LOCAL | SELL | TRADE)
                    feed.append((ev, e_ns, recv_ns, float(d["p"]), float(d["q"])))
                else:
                    n_skip += 1

    # 按 (exch_ts, local_ts) 排序；并保证 local_ts > exch_ts（框架要求喂价延迟为正）
    feed.sort(key=lambda r: (r[1], r[2]))
    fixed = 0
    for i, r in enumerate(feed):
        exch_ts, local_ts = r[1], r[2]
        if local_ts <= exch_ts:
            feed[i] = (r[0], exch_ts, exch_ts + 1, r[3], r[4])
            fixed += 1

    # 对照模式：统一改写喂价延迟（信号到达时序同比例平移，市场模拟不变）
    if args.assume_feed_latency_ms is not None:
        lag_ns = args.assume_feed_latency_ms * 1_000_000
        for i, r in enumerate(feed):
            feed[i] = (r[0], r[1], r[1] + lag_ns, r[3], r[4])
        fixed = 0

    arr = np.zeros(len(feed), dtype=DTYPE)
    for i, (ev, exch_ts, local_ts, px, qty) in enumerate(feed):
        arr[i] = (ev, exch_ts, local_ts, px, qty, 0, 0, 0.0)
    snap_arr = np.zeros(len(snap), dtype=DTYPE)
    for i, (ev, exch_ts, local_ts, px, qty) in enumerate(snap):
        snap_arr[i] = (ev, exch_ts, local_ts, px, qty, 0, 0, 0.0)

    feed_path = f"{args.prefix}_feed.npz"
    snap_path = f"{args.prefix}_snap.npz"
    np.savez(feed_path, data=arr)
    np.savez(snap_path, data=snap_arr)

    lat = [r[2] - r[1] for r in feed]
    print(f"lines: {n_lines} (skipped {n_skip})")
    print(f"feed events: {len(arr)} rows -> {feed_path}")
    print(f"snapshot levels: {len(snap_arr)} -> {snap_path}")
    print(f"feed latency ms: p50={sorted(lat)[len(lat)//2]/1e6:.0f} p90={sorted(lat)[int(len(lat)*0.9)]/1e6:.0f} (fixed {fixed} rows)")


if __name__ == "__main__":
    main()
