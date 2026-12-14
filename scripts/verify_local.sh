#!/bin/bash
# 高频指标计算本地验证套件（可在 AWS 复跑）
#
# 用法：
#   ./scripts/verify_local.sh <capture1.jsonl> [capture2.jsonl ...]
#
# 验证项：
#   1. 全量测试（194 个单测/集成测试，含 mock WS）
#   2. 确定性：同数据两次评估，报告逐字节一致
#   3. 性能基准：16 信号逐行计算吞吐
#   4. 数值交叉校验：Rust 因子值 vs 独立 Python 实现，逐值比对（容差 1e-9）
set -e
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
TOOLCHAIN=1.85.0

CAPTURES=("$@")
if [ ${#CAPTURES[@]} -eq 0 ]; then
  echo "usage: $0 <capture1.jsonl> [capture2.jsonl ...]"
  exit 1
fi

echo "===== 1/4 全量测试 ====="
cargo +$TOOLCHAIN test 2>&1 | grep "test result" | tee /tmp/verify_tests.txt
grep -q "test result: FAILED" /tmp/verify_tests.txt && { echo "FAIL: 有测试失败"; exit 1; }

echo "===== 2/4 确定性 ====="
cargo +$TOOLCHAIN run --release --example signal_eval_demo -- "${CAPTURES[@]}" /tmp/verify_det1.md > /dev/null 2>&1
cargo +$TOOLCHAIN run --release --example signal_eval_demo -- "${CAPTURES[@]}" /tmp/verify_det2.md > /dev/null 2>&1
if cmp -s /tmp/verify_det1.md /tmp/verify_det2.md; then
  echo "PASS: 两次运行报告逐字节一致 ($(md5 -q /tmp/verify_det1.md 2>/dev/null || md5sum /tmp/verify_det1.md | cut -d' ' -f1))"
else
  echo "FAIL: 两次运行不一致"; exit 1
fi

echo "===== 3/4 性能基准 ====="
cargo +$TOOLCHAIN run --release --example factor_bench -- "${CAPTURES[@]}" 2>/dev/null

echo "===== 4/4 数值交叉校验（全信号全序列） ====="
cargo +$TOOLCHAIN run --release --example factor_dump -- "${CAPTURES[@]}" /tmp/verify_dump.jsonl 1 > /dev/null 2>&1
python3 scripts/factor_crosscheck.py /tmp/verify_dump.jsonl

echo
echo "===== 验证全部通过 ====="
