#!/usr/bin/env bash
# B2: AWS 双所 7 天实录启动脚本（在 ~/RustHFTSignals 内执行）
# 用法：bash scripts/aws_record_7d.sh [小时数，默认 168]
#
# 启动 3 个采集进程（nohup 后台，日志在 logs/）：
#   1. Binance fstream BTCUSDC 永续（bookTicker/depth20/diff/aggTrade + REST 引导）
#   2. Binance fstream ETHUSDC 永续
#   3. OKX BTC-USDT-SWAP（trades + books5，lead-lag 参照）
set -u
cd "$(dirname "$0")/.."
HOURS=${1:-168}
mkdir -p logs data_usdc_fut data_usdc_fut_eth okx_data
STAMP=$(date +%Y%m%d_%H%M%S)

echo "启动 7 天（${HOURS}h）双所实录，日志前缀 logs/rec_${STAMP}"
nohup node scripts/data_recorder.mjs record BTCUSDC ./data_usdc_fut ${HOURS} futures > logs/rec_${STAMP}_btcusdc.log 2>&1 &
echo "  BTCUSDC 永续 pid=$!"
nohup node scripts/data_recorder.mjs record ETHUSDC ./data_usdc_fut_eth ${HOURS} futures > logs/rec_${STAMP}_ethusdc.log 2>&1 &
echo "  ETHUSDC 永续 pid=$!"
nohup node scripts/okx_recorder.mjs record BTC-USDT-SWAP ./okx_data ${HOURS} > logs/rec_${STAMP}_okx.log 2>&1 &
echo "  OKX BTC-USDT-SWAP pid=$!"
sleep 15
echo "--- 15s 后各进程状态与首行日志 ---"
for f in logs/rec_${STAMP}_*.log; do echo "[$f]"; head -5 "$f"; done
echo
echo "监控：tail -f logs/rec_${STAMP}_*.log"
echo "检查行数：wc -l data_usdc_fut/*.jsonl okx_data/*.jsonl"
echo "停止：pkill -f 'data_recorder|okx_recorder'"
