# Runbook: AWS 东京实例环境搭建与 7 天双所实录（B1→B2）

**对象**：Binance USDC 永续（maker 0/taker 4bps 主战场）+ OKX 参照 · **产出**：tick 级 L2 数据（maker v2 回测硬前提）

## 0. 前置检查（实例上执行）

```bash
uname -m && cat /etc/os-release | head -2
# 需要出网权限（443）；磁盘预留 ≥ 30 GB（7 天双所 ≈ 15~25 GB）
curl -s -o /dev/null -w "fapi: %{http_code}\n" https://fapi.binance.com/fapi/v1/ping   # 期望 200
curl -s -o /dev/null -w "okx: %{http_code}\n" https://www.okx.com/api/v5/public/time    # 期望 200
```

> 本地开发机对 fapi 网络阻断（HTTP 000），AWS 上应正常——**这一条通过即解锁全部 fstream 路径**。若失败先查安全组出站规则。

## 1. 工具链安装

```bash
# Node（≥ 20，自带 WebSocket 客户端）
curl -fsSL https://deb.nodesource.com/setup_20.x | sudo -E bash - && sudo apt-get install -y nodejs   # Amazon Linux 用对应包管理器
# Rust 双工具链（1.85.0 主构建 / 1.91.1 hftbacktest）
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain 1.85.0
source ~/.cargo/env && rustup toolchain install 1.91.1 --profile minimal
# Python（numpy + catboost，研究脚本用）
sudo apt-get install -y python3 python3-pip
pip3 install --user numpy catboost
```

## 2. 拉取代码与构建自检

```bash
git clone https://github.com/power1588/RustHFTSignals.git && cd RustHFTSignals
export PATH="$HOME/.cargo/bin:$PATH"
cargo +1.85.0 test --lib 2>&1 | grep "test result"        # 期望: 200 passed; 0 failed
cargo +1.91.1 build --release --manifest-path hft-runner/Cargo.toml 2>&1 | tail -1   # 期望: Finished
node scripts/test_recorders.mjs                            # 期望: ALL PASS（mock 自测 9 项）
```

> 任何一步失败：把终端输出贴回群里（3 号爱马仕会诊断），不要自行改代码。

## 3. 启动 7 天双所实录（B2）

```bash
bash scripts/aws_record_7d.sh 168        # 168 小时 = 7 天
```

脚本拉起 3 个后台进程（BTCUSDC/ETHUSDC 永续 + OKX BTC-USDT-SWAP），15 秒后打印各进程状态与首行日志。**看到三份日志都有 `connected` 与逐分钟 `[t=..s] N lines` 进度行即为启动成功。**

## 4. 日常监控（每天看一次即可）

```bash
# 存活：3 个进程在
pgrep -fl 'data_recorder|okx_recorder' | wc -l    # 期望 3
# 进度：行数持续增长、速率正常（BTCUSDC 永续 ~50-150 行/s）
tail -3 logs/rec_*.log
wc -l data_usdc_fut/*.jsonl | tail -2
# 磁盘
df -h . | tail -1
```

**异常处置**：
- 进程消失 → 看对应日志末尾（重连风暴会自动退避 10s→60s；连续失败 30 分钟以上才需要干预：`bash scripts/aws_record_7d.sh` 重启，文件按小时追加不覆盖）
- 进度行速率归零 10 分钟以上 → 重启（同上）
- 磁盘 < 5 GB → `gzip data_usdc_fut/*.jsonl`（旧的先行压缩）

## 5. 数据回传与回测交接（B3 前置）

录制满 7 天后二选一：
- **方案 a（推荐）**：数据留在 AWS，在实例上直接跑回测（hft-runner 已含全部逻辑，命令见 SPEC_MAKER_V2 票 B3，届时群里发）
- **方案 b**：`rsync -avz --partial data/ <本地>:` 传回 macmini3 分析（~20 GB，视带宽）

## 6. 提醒（共识纪律）

- 数据不进 git（.gitignore 已覆盖）；进度以日志 + 行数截图回群为准
- kill criteria：7 天回测 maker v2 费后净期望 ≥ +0.5bp/fill 且斜率为正才继续（ADR-0001）
- 期间 3 号爱马仕在本地并行推进 A5（maker v2 状态机 + 现货冒烟），随时可 pull 最新代码同步
