#!/usr/bin/env python3
"""C5：下载 data.binance.vision futures/um/daily/metrics（5min 粒度 OI 历史，回填源）。

metrics CSV 列（实测）：create_time, symbol, sum_open_interest,
sum_open_interest_value, count_toptrader_long_short_ratio,
sum_toptrader_long_short_ratio, count_longshort_ratio, sum_taker_long_short_vol_ratio

用法：python3 scripts/fetch_metrics.py <SYMBOL> <start> <end>   # 日期 YYYY-MM-DD
"""
import io
import sys
import urllib.request
import zipfile
from datetime import date, timedelta
from pathlib import Path

BASE = "https://data.binance.vision/data/futures/um/daily/metrics"


def fetch_day(sym: str, d: date, outdir: Path) -> int:
    stamp = d.strftime("%Y-%m-%d")
    url = f"{BASE}/{sym}/{sym}-metrics-{stamp}.zip"
    dest = outdir / f"{sym}_{d.strftime('%Y%m%d')}.csv"
    if dest.exists():
        return 0
    try:
        with urllib.request.urlopen(url, timeout=60) as r:
            blob = r.read()
    except Exception as e:
        print(f"  miss {stamp}: {e}")
        return 0
    with zipfile.ZipFile(io.BytesIO(blob)) as z:
        name = z.namelist()[0]
        content = z.read(name)
    dest.write_bytes(content)
    return len(content.strip().splitlines())


def main():
    sym, start, end = sys.argv[1], sys.argv[2], sys.argv[3]
    outdir = Path(__file__).resolve().parent.parent / "data_perp" / "metrics"
    outdir.mkdir(parents=True, exist_ok=True)
    d0 = date.fromisoformat(start)
    d1 = date.fromisoformat(end)
    d = d0
    total = 0
    while d <= d1:
        total += fetch_day(sym, d, outdir)
        d += timedelta(days=1)
    n = len(list(outdir.glob(f"{sym}_*.csv")))
    print(f"metrics: {sym} {start}..{end} -> {n} 天文件（data_perp/metrics/），合计 {total:,} 行")


if __name__ == "__main__":
    main()
