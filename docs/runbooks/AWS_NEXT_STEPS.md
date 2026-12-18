# 东京 AWS 服务器推进指南（B2 录制 → B3 回测 → B4 裁决）

**日期**：2026-12-18 · **对象**：RustHFTSignals develop 分支（最新 `f0eab47`）· **配套**：详细环境搭建见 `docs/runbooks/AWS_SETUP.md`，本文是接下来的完整操作序列

---

## 阶段总览

| 阶段 | 内容 | 耗时 | 产出 |
|---|---|---|---|
| **B2** | 双所 7 天实录（含 fapi 流） | 7 天挂机 | tick 级 L2 + 资金费率 + OI |
| **B3** | 数据转换 + maker v2 回测 | 半天 | 费后净期望报告 |
| **B4** | kill criteria 裁决 | 1 小时 | 继续/终止判定 |

---

## 一、启动前（一次性，10 分钟）

```bash
# 1. 拉最新代码（含 fapi 流扩展与 C1/C2 因子）
cd ~/RustHFTSignals && git pull

# 2. 连通性自检（三条都应 200/通）
curl -s -o /dev/null -w "fapi: %{http_code}\n" https://fapi.binance.com/fapi/v1/ping
curl -s -o /dev/null -w "fstream DNS: %{http_code}\n" "https://fstream.binance.com"
curl -s -o /dev/null -w "okx: %{http_code}\n" https://www.okx.com/api/v5/public/time

# 3. 构建自检（两项都要绿）
export PATH="$HOME/.cargo/bin:$PATH"
cargo +1.85.0 test --lib 2>&1 | grep "test result"     # 期望 207 passed; 0 failed
node scripts/test_recorders.mjs                        # 期望 ALL PASS
```

**任何一步失败**：把完整终端输出贴回飞书群，不要自行改代码。

## 二、B2：启动 7 天双所实录

```bash
bash scripts/aws_record_7d.sh 168
```

拉起 3 个进程：
1. **BTCUSDC 永续**（fstream：bookTicker/depth20/diff/aggTrade/**markPrice@1s** + 60s OI 轮询 + REST 深度引导）
2. **ETHUSDC 永续**（同上）
3. **OKX BTC-USDT-SWAP**（trades + books5，lead-lag 参照）

**启动成功的标志**（15 秒后脚本自动打印）：
- 三份日志都有 `connected`
- BTC/ETH 日志有 `[bootstrap] REST depth snapshot written`
- 逐分钟出现 `[t=..s] N lines (.../s ... MB)` 进度行

### 日常监控（每天一次，5 分钟）

```bash
pgrep -fl 'data_recorder|okx_recorder' | wc -l   # 期望 3
tail -3 logs/rec_*.log                            # 进度行在涨
wc -l data_usdc_fut/*.jsonl | tail -2             # 行数持续增长
df -h . | tail -1                                 # 磁盘余量（预留 ≥30GB）
```

### 录制中期抽查（第 2~3 天做一次）

```bash
# 抽查数据行格式（应看到 markPrice 与 openInterest 行）
head -50 data_usdc_fut/*.jsonl | grep -o '"stream":"[^"]*"' | sort | uniq -c
# 统计回放（Rust 端，验证零坏行）
cargo +1.85.0 run --release --example data_recorder -- stats data_usdc_fut/BTCUSDC_*.jsonl 2>/dev/null | tail -8
```

### 异常处置

| 症状 | 处置 |
|---|---|
| 进程消失 | 看对应日志末尾；直接重跑 `bash scripts/aws_record_7d.sh`（按小时追加不覆盖） |
| 进度速率归零 10 分钟+ | 同上重启 |
| 磁盘 < 5GB | `gzip data_usdc_fut/$(ls data_usdc_fut | head -1)` 旧文件先行压缩 |
| OI poll failed 频繁 | 不致命（markPrice 流里仍有资金费率），继续跑 |

## 三、B3：满 7 天后转回测（半天）

```bash
cd ~/RustHFTSignals

# ── 1. 面板生成（17+2=19 信号，含 vpin/trade_run/book_slow_ema）──
cargo +1.85.0 run --release --example factor_dump -- data_usdc_fut/*.jsonl /tmp/panel_btc_perp.jsonl 1

# ── 2. 模型信号导出（CatBoost 100×4 训练 + OOS 概率）──
python3 scripts/alpha_gating.py /tmp/panel_btc_perp.jsonl /tmp/panel_btc_perp.jsonl /tmp/perp_gating.md /tmp/signal_perp_oos.jsonl
# 注：首个参数为训练面板；双币版待 ETH 面板另跑

# ── 3. 门控导出（流方向/大单冷却/VPIN 宽度）──
python3 scripts/export_gate_signals.py /tmp/panel_btc_perp.jsonl /tmp/gate_perp.jsonl

# ── 4. npz 转换（jsonl_to_npz 已兼容 futures 载荷）──
python3 scripts/jsonl_to_npz.py --prefix /tmp/hbt_perp data_usdc_fut/*.jsonl

# ── 5. maker v2 回测（USDC perp：maker 0 / taker 4bps，tick 0.1 / lot 0.001）──
cd hft-runner && cargo +1.91.1 build --release
./target/release/hft-runner /tmp/hbt_perp_feed.npz /tmp/hbt_perp_snap.npz \
  0.20 0.002 0.01 0.0 0.0004 /tmp/b3_result \
  /tmp/signal_perp_oos.jsonl fixed none 0 maker /tmp/gate_perp.jsonl 0.1 0.001
```

### 结果计算（费后净期望，B4 的输入）

```bash
python3 - <<'EOF'
import csv
r = list(csv.reader(open('/tmp/b3_result/microprice_taker0.csv')))[-1]
bal, pos, fee, trades, price = float(r[1]), float(r[2]), float(r[3]), int(float(r[6])), float(r[7])
gross = bal + pos * price
net = gross - fee
# 每笔 maker 成交的费后净期望（bp/fill，按单笔名义折算）
per_fill_bp = net / (trades * 0.002 * price) * 1e4 if trades else 0
print(f"毛利 {gross:+.2f} | 费用 {fee:.1f} | 净 {net:+.2f} | 成交 {trades:,}")
print(f"费后净期望：{per_fill_bp:+.2f} bp/fill（kill 线 = +0.5bp/fill）")
EOF
```

## 四、B4：裁决（1 小时）

**判定规则**（grill 已锁，写入 spec）：
- 费后净期望 **≥ +0.7bp/fill** → 继续推进（进入实时化 spec）
- **≤ +0.3bp/fill** → 终止 maker v2 方向，归档报告
- **灰区（0.3~0.7）** → 续录 7 天（14 天终判）

裁决结果整理：把第三步的输出 + 判定贴回飞书群，由 3 号爱马仕（本机）出正式裁决文档并同步云文档/spec。

## 五、协作纪律（共识）

- 数据不进 git；进度以日志 + `wc -l` 输出贴群为准
- 任何报错贴**完整终端输出**（不要截图裁剪）
- 实例上不修改代码——所有改动走「本机开发 → push → AWS pull」
- B2 录制期间本机并行推进 C3（多重检验校正）与其它研究票，互不阻塞

## 六、常用速查

```bash
git pull                                          # 同步最新
pkill -f 'data_recorder|okx_recorder'             # 停录制
bash scripts/aws_record_7d.sh 168                 # 启动/重启录制
python3 scripts/calibrate_tick_lot.py data_usdc_fut/BTCUSDC_*.jsonl   # 复核 tick/lot
du -sh data_usdc_fut okx_data logs                # 数据体积
```
