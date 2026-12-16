#!/usr/bin/env python3
"""A1: 从 data.binance.vision 下载 Binance USDC 永续 aggTrades 并转 jsonl。

- 源：data/futures/um/daily/aggTrades/<SYM>/<SYM>-aggTrades-YYYY-MM-DD.zip
- 输出：data_usdc/<SYM>_<YYYYMMDD>.jsonl，行格式 {"ts":ms,"price":f,"qty":f,"m":bool}
  （m = is_buyer_maker：true = taker 卖进买侧 → 被动方为买方）
用法：python3 scripts/fetch_aggtrades.py <SYM> <YYYY-MM-DD> [<YYYY-MM-DD> ...]
"""
import csv
import io
import json
import sys
import urllib.request
import zipfile
from pathlib import Path

BASE = "https://data.binance.vision/data/futures/um/daily/aggTrades"


def fetch_day(sym: str, day: str, out_dir: Path) -> Path:
    out = out_dir / f"{sym}_{day.replace('-', '')}.jsonl"
    if out.exists() and out.stat().st_size > 0:
        print(f"skip (exists): {out}")
        return out
    url = f"{BASE}/{sym}/{sym}-aggTrades-{day}.zip"
    print(f"fetch {url} ...")
    with urllib.request.urlopen(url, timeout=120) as r:
        blob = r.read()
    n = 0
    with zipfile.ZipFile(io.BytesIO(blob)) as z:
        with z.open(z.namelist()[0]) as f:
            reader = csv.reader(io.TextIOWrapper(f, "utf-8"))
            header = next(reader)
            assert header[0] == "agg_trade_id", header
            with open(out, "w") as w:
                for row in reader:
                    # agg_trade_id, price, quantity, first_trade_id, last_trade_id, transact_time, is_buyer_maker
                    w.write(json.dumps({
                        "ts": int(row[5]),
                        "price": float(row[1]),
                        "qty": float(row[2]),
                        "m": row[6] == "true",
                    }) + "\n")
                    n += 1
    print(f"written {out} ({n:,} trades)")
    return out


def main():
    sym = sys.argv[1]
    days = sys.argv[2:]
    if not days:
        sys.exit("need at least one day (YYYY-MM-DD)")
    out_dir = Path("data_usdc")
    out_dir.mkdir(exist_ok=True)
    for d in days:
        fetch_day(sym, d, out_dir)


if __name__ == "__main__":
    main()
