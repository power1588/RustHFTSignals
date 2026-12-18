#!/usr/bin/env bash
# B2 录制启动脚本（v2，修正分钟换算 bug）
#
# 用法：bash scripts/aws_record_7d.sh [天数=3] [符号列表，默认 "BTCUSDC"]
#   例：bash scripts/aws_record_7d.sh 3            # 3 天，仅 BTCUSDC 永续
#       bash scripts/aws_record_7d.sh 3 "BTCUSDC ETHUSDC"  # 双币
#
# 推荐用 systemd-run 启动（脱离 hermes-gateway cgroup，网关重启不影响）：
#   sudo systemd-run --unit=rhs-recorder --property=Restart=on-failure \
#     bash -c 'cd ~/RustHFTSignals && FOREGROUND=1 bash scripts/aws_record_7d.sh 3'
#
# 磁盘保底：每小时压缩上一整点的 jsonl（zstd 缺省 gzip）——配套 cron：
#   7 * * * * cd ~/RustHFTSignals && bash scripts/hourly_compress.sh >> logs/compress.log 2>&1
#
# 停止：sudo systemctl stop rhs-recorder（或 pkill -f 'data_recorder|okx_recorder'）
set -u
cd "$(dirname "$0")/.."

DAYS=${1:-3}
SYMBOLS=${2:-"BTCUSDC"}
MINUTES=$((DAYS * 60))   # 关键修正：记录器的时长参数是分钟
mkdir -p logs data_usdc_fut
STAMP=$(date +%Y%m%d_%H%M%S)

echo "启动 ${DAYS} 天（${MINUTES} 分钟）实录：${SYMBOLS}"
PIDS=()
for SYM in ${SYMBOLS}; do
  OUTDIR="./data_usdc_fut"
  if [ "$SYM" != "BTCUSDC" ]; then OUTDIR="./data_usdc_fut_$(echo "$SYM" | tr 'A-Z' 'a-z')"; fi
  if [ "${FOREGROUND:-0}" = "1" ]; then
    # systemd 单元内：前台运行，由 wait 兜底（Restart=on-failure 生效）
    node scripts/data_recorder.mjs record "$SYM" "$OUTDIR" "$MINUTES" futures &
  else
    nohup node scripts/data_recorder.mjs record "$SYM" "$OUTDIR" "$MINUTES" futures \
      > "logs/rec_${STAMP}_$(echo "$SYM" | tr 'A-Z' 'a-z').log" 2>&1 &
  fi
  echo "  ${SYM} 永续 pid=$!"
  PIDS+=($!)
done
sleep 15
echo "--- 15s 后状态 ---"
for f in "logs/rec_${STAMP}"_*.log; do [ -f "$f" ] && echo "[$f]" && head -5 "$f"; done
if [ "${FOREGROUND:-0}" = "1" ]; then
  wait "${PIDS[@]}"
fi
echo "监控：tail -f logs/rec_${STAMP}_*.log"
echo "检查行数：wc -l data_usdc_fut/*.jsonl"
