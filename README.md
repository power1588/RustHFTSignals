# 🚀 RustHFTSignals — 高频微观结构信号研究系统

[![Rust](https://img.shields.io/badge/rust-1.85+-orange.svg)](https://www.rust-lang.org)
[![Tests](https://img.shields.io/badge/tests-212%2F212-brightgreen.svg)]()
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

基于 Rust 的高性能加密货币高频信号研究系统：**数据采集 → 因子计算 → 信号质量评估 → 机器学习建模 → 执行级回测（hftbacktest）** 全链闭环，含 Rust/Python 双实现交叉校验与多重检验校正的研究纪律。

## 📊 信号库（网格级，250ms 决策粒度）

### 簿失衡族（预测力最强——经多重检验校正确认的信息源，1s 命中率 0.87+）

| 信号 | 含义 |
|---|---|
| `top_imbalance` | 顶档买卖量失衡（与 microprice 解析同构） |
| `microprice_offset` | 一阶微观价偏离中价（标准化） |
| `microprice_gated` | \|offset\|≥0.3 门控版（少而精） |
| `queue_race` | 顶档队列竞争概率 |
| `obi_l5` | 五档累计订单簿失衡 |
| `composite_alpha` | 复合信号（L1/L5/micro/taker 加权） |

### 流失衡族（中坚梯队）

| 信号 | 含义 |
|---|---|
| `taker_s` | 主动成交流失衡 |
| `hawkes_flow` | Hawkes 自激发买卖到达核失衡（τ=2s 簇发不对称） |
| `mlofi_l5` | 多档订单流失衡（MLOFI） |
| `net_passive_z` | 净撤单 z 分数（被动方撤退强度） |
| `trade_run` | 成交游程失衡（最长同向 run，量归一；Aperiodic 论文日线幸存族） |

### 状态/门控族（不定向，供门控与宽度调节）

| 信号 | 含义 |
|---|---|
| `vpin` | 体钟桶化流失衡（知情流概率，宽度/波动门控） |
| `spread_z` | 点差 z 分数 |
| `trade_intensity_z` | 成交到达强度 z |
| `book_slow_ema` | 顶档失衡 300s 慢 EMA（时间平均簿——**长 horizon 冠军 0.57@2h，与瞬时簿互补**） |

### 特征族（ML 面板输入）

| 信号 | 含义 |
|---|---|
| `vwap_spread` | 成交 VWAP 与中价价差 |
| `trade_sign_acf` | 成交方向自相关 |
| `rv_jump_ratio` | 已实现波动跳变比 |
| `book_update_imbalance` | 深度逐档更新失衡 |

### 冲击族（Aperiodic 论文第二梯队，待多日复验）

| 信号 | 含义 |
|---|---|
| `kyle_lambda` | Kyle λ 无量纲代理（滚动 ρ(收益, 带符号流)） |
| `amihud` | Amihud 非流动性（\|r\|/名义额） |
| `large_trade_reversal` | 大单后前向收益事件研究（无前视成熟机制） |
| `impact_asymmetry` | 买卖方向冲击不对称 |

另有事件级 `FactorCalculator` 框架因子（OFI/修正 OFI/价格冲击/大单/事件级 VPIN 等）走实时路径，与网格面板并存。

**ML 面板** = 17 信号 + 10 原始量（26 维）；CatBoost 100×4 生产选型（1s OOS AUC 0.866、ETH 迁移 0.878、34µs/行推理）。

## 🏗️ 系统架构

```
采集（Node，全速 TLS）                  研究（Rust + Python 交叉校验）
scripts/data_recorder.mjs ──jsonl──► examples/factor_dump ──面板──► ML 建模/门控
  spot / futures(fstream,含              │
  markPrice+OI) / OKX                    ▼
scripts/okx_recorder.mjs        src/backtest/signal_eval（250ms 无前视
                                       harness：命中率/含费 PnL/多 horizon）
                                        │
                                        ▼
                          hft-runner（hftbacktest 0.9.4 执行级回测）
                          taker / maker v2（门控+库存偏移+post-only）
                          双时延 feed / 排队模型 / 可参数化费率
```

## 🚀 快速开始

```bash
# 构建 + 测试（212 个单测，含全部因子 golden 手算）
cargo +1.85.0 test --lib
cargo +1.91.1 build --release --manifest-path hft-runner/Cargo.toml

# 采集（现货；futures 走 fstream 含 markPrice@1s + 60s OI 轮询）
node scripts/data_recorder.mjs record BTCUSDC ./data_fut 0 futures
node scripts/test_recorders.mjs          # mock WS 自测（9 项）

# 信号质量报告（SIGNAL_EVAL_HORIZONS 可自定义 horizon）
cargo +1.85.0 run --release --example signal_eval_demo -- data24/*.jsonl report.md

# 因子交叉校验（Rust/Python 全序列逐值比对）
cargo +1.85.0 run --release --example factor_dump -- data.jsonl /tmp/dump.jsonl 1
python3 scripts/factor_crosscheck.py /tmp/dump.jsonl

# 执行级回测（maker v2：maker 0 / taker 4bps，USDC perp tick/lot）
./hft-runner/target/release/hft-runner feed.npz snap.npz 0.20 0.002 0.01 \
  0.0 0.0004 out/ signal.jsonl fixed none 0 maker gate.jsonl 0.1 0.001
```

## 🔬 研究纪律（本项目的核心资产）

- **双实现交叉校验**：全部网格因子有独立 Python 复刻，全序列逐值一致才入库
- **golden 手算测试**：每个因子至少 3 个手推期望值单测（212/212）
- **多重检验校正**：`scripts/multiple_testing.py`（Romano-Wolf 标签平移 null）——家族临界值 10.26，簿失衡族 t 171~234 稳过
- **费后口径**：hftbacktest 的 balance 不含费（实测判定）——净收益 = balance + 仓位×价 − fee
- **诚实报告**：所有验收含「它不解决什么」与局限性声明，负结果照常归档

## 📌 关键研究结论（详见 docs/quality_reports/）

1. **预测力真实但单源集中**：26 特征 CatBoost ≈ microprice 单特征（全 horizon ±0.004）；AUC 衰减曲线 0.978@250ms → 0.611@10s
2. **结构性天花板**：BTC 1s 价格移动均值 0.25bp/回合 vs taker 费 15bp/回合——1s 尺度 taker 在正费率下无盈利空间
3. **毒流常数**：USDC 永续假想 maker 成交平均 markout ≈ −0.5bp（6 数据集复现外部 1.48 亿样本常数）；门控（大单回避 6/6、流方向 4/6）可条件化改善
4. **maker v2 冒烟**：门控 + post-only 使毛利翻转（−4.34 → +2.82/839 fill）
5. **时间平均簿**：`book_slow_ema` 0.569@2h——瞬时簿信号（一 bar 耗尽）之外的独立 horizon 分量

**当前阶段**：Binance USDC 永续（maker 0 / taker 4bps）maker v2 验证——AWS 东京 3 天 tick 级实录进行中，回测裁决线 +0.5bp/fill（见 `docs/SPEC_MAKER_V2.md` 与 ADR-0001）。

## 📚 文档索引

- `docs/SPEC_SIGNAL_LIBRARY_V2.md` — 主 spec（信号库研究全史，22 个验收附录）
- `docs/SPEC_MAKER_V2.md` — 当前阶段 spec（两线推进 + grill 决议）
- `docs/adr/0001-usdc-perp-market.md` — 市场与 kill criteria 决策记录
- `docs/runbooks/AWS_SETUP.md` / `AWS_NEXT_STEPS.md` — AWS 录制与回测操作手册
- `docs/quality_reports/` — 30+ 份验收报告（全部可重放）

## 🛠️ 技术栈

Rust 1.85（主构建）/ 1.91（hftbacktest MSRV）· Node 20（采集，TLS 指纹全速）· Python 3 + numpy + catboost（研究脚本）· hftbacktest 0.9.4（排队/费用/时延模型）

## 📄 许可证

MIT License

## ⚠️ 免责声明

本项目仅用于研究和教育目的。历史回测结果不代表未来收益；实际交易存在风险。
