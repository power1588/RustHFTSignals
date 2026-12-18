#!/usr/bin/env bash
# 每小时磁盘保底：压缩上一整点已轮转关闭的 *.jsonl（跳过 70 分钟内仍在写的文件）
# 用 zstd（缺省回退 gzip），压缩后删除原文件
# cron：7 * * * * cd ~/RustHFTSignals && bash scripts/hourly_compress.sh >> logs/compress.log 2>&1
set -u
cd "$(dirname "$0")/.."

find data_usdc_fut data_usdc_fut_* okx_data -name '*.jsonl' -type f -mmin +70 2>/dev/null | while read -r f; do
  if command -v zstd >/dev/null 2>&1; then
    zstd -T0 -q "$f" && rm -f "$f"
  else
    gzip -q "$f"
  fi
done
echo "[$(date '+%F %T')] compress done: $(find data_usdc_fut data_usdc_fut_* okx_data -name '*.zst' -o -name '*.gz' 2>/dev/null | wc -l) archived files, $(du -sh data_usdc_fut 2>/dev/null | cut -f1) in data_usdc_fut"
