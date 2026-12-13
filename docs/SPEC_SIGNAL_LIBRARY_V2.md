# RustHFTSignals 信号库扩充 v2 — Spec 与 Ticket 图

- 日期：2026-12-13
- 状态：待用户批准（批准后开工）
- 上游输入：《高频微观结构信号库扩充研究》 https://tcn7swgvyyvm.feishu.cn/docx/UTEEdOCHAo1HfgxclgocpniInCe
- 分支：`feat/signal-library-v2`（基于已切镜像接入点的本地提交）

---

## Problem

仓库现有 12 个因子，文献梳理出 20 个候选新信号；需要锁定第一阶段的范围、数据粒度、验收标准与交付方式，使扩充可验证、可回归、可评审。

## Solution（已锁定决策，来自 2026-12-13 grill 共识）

1. **定位**：回测可验证的信号库。每个新信号交付可复现的质量报告，不承诺实盘（本机镜像时延 p50 约 144ms）。
2. **第一阶段范围**：T1 低难度 6 信号——microprice 偏离、OBI-L1/L5、taker 成交失衡、买卖 VWAP 偏离、thin-book flag、成交强度 z 分数。
3. **数据粒度**：depth20@100ms 快照流（6 信号无一依赖事件级粒度）；增量簿推迟至第二阶段 MLOFI/撤单时再决策。
4. **验收标准**：双指标——分层 horizon（100ms/500ms/1s/5s）× 紧凑价差命中率 + 含费模拟 Sharpe；用真实采集数据回放，走现有回测引擎。
5. **交付节奏**：每信号一票，竖切（因子模块 → mock 单测 → 挂入 harness → 质量报告 → PR）。
6. **Backlog（本轮不排期）**：T2 合约族（fapi 连通未解决）、T3 模型化（复合信号/CatBoost/Hawkes/DeepLOB）、MLOFI 与撤单类。

## User Stories

1. 作为研究员，我要一条命令启动三流采集（bookTicker + depth20@100ms + aggTrade）并落 JSONL，以便获得可回放的数据集。
2. 作为量化开发者，我要 6 个新因子计算器与现有 Calculator 接口风格一致，以便直接挂进生产管线。
3. 作为验收者，我要每个信号一键生成质量报告（分层命中率 + 含费 Sharpe），以便决定信号去留。
4. 作为维护者，我要 mock 单测覆盖全部新因子，以便 cargo test 作为回归门禁。

## Implementation Decisions

- **新模块**（接口对齐现有 Calculator 模式，全部 O(1) 增量更新）：
  - `src/factors/microprice.rs` — 微观价偏离（I = Qb÷(Qb+Qa)；micro = I×Pa + (1−I)×Pb；信号 = (micro−mid)÷(0.5×spread)）
  - `src/factors/book_imbalance_ml.rs` — 多层失衡 OBI-L1/OBI-L5（前 m 档量差÷总量）
  - `src/factors/taker_imbalance.rs` — 滚动 taker 成交失衡（窗口内按 m 符号与 q 聚合）
  - `src/factors/vwap_spread.rs` — 买卖 VWAP 偏离（窗口买方 VWAP − 卖方 VWAP，按价差归一）
  - `src/factors/spread_state.rs` — thin-book flag + 价差 z 分数
  - `src/factors/trade_intensity.rs` — 成交强度 z 分数
- **采集器**：新增 `examples/data_recorder.rs`（或独立 bin），复用 `BinanceWebSocketClient` + `BINANCE_WS_BASE` 镜像，JSONL 每条带 recvTs；必须带重连（Binance WS 24h 强制断连）。
- **回测 harness**：扩展现有 `src/backtest/`——回放 JSONL → 250ms 均匀网格特征面板（分母下限 flooring）→ horizon 标签（未来 mid 变化方向，阈值半个价差）→ 分层命中率（含紧凑价差状态切分）+ 含费模拟 Sharpe → per-signal markdown 报告。
- **信号生成器**：本阶段不动（复合分数+门控属第二阶段）。
- 工程纪律：`cargo +1.85.0` 构建（rustc ≥1.100 与 redis 0.24 冲突）；新示例不得写死主站地址。

## Testing Decisions

- 每因子 mock 单测：手工构造已知输入序列 → 断言输出数值（含边界：空簿、单边簿、除零下限）。
- 回放 golden 测试：用固定小数据集（fixture JSONL）跑 harness，报告数值与基线一致。
- 集成冒烟：`cargo +1.85.0 test` 全绿 + 实时 30s 跑通一个新因子示例。

## Out of Scope

实盘执行与低延迟部署、增量订单簿、MLOFI/净撤单/trade-sign ACF（第二阶段）、T2 合约族、T3 模型化、复合信号与门控、执行成本精细建模、仓位/资金管理。

## Open Questions（明确推迟，带默认值）

| 问题 | 默认值 | 收敛时机 |
|---|---|---|
| 含费回测的手续费假设 | taker 0.075%，配置化 | TICKET-1 开工时 |
| 验收数据集长度 | 初始 4 小时，终验 24 小时 | TICKET-0 完成后 |
| 币种 | BTCUSDT 为主，ETHUSDT 复验 | TICKET-0 完成后 |

---

## Ticket 图（9 票，含阻塞边）

| 票 | 内容 | 验收标准 | 阻塞边 |
|---|---|---|---|
| TICKET-0 采集与回放 | data_recorder：三流订阅→JSONL 落盘（带 recvTs、重连、断点续采）；回放读入与统计 | 连续采集 ≥4h 无人值守；回放统计 msg/s 与时延 | 无 |
| TICKET-1 回测 harness | 250ms 网格面板 + horizon 标签 + 双指标 + per-signal 报告 | fixture golden 测试通过；报告可复现 | 无（与 TICKET-0 并行；联调需两者齐） |
| TICKET-2 microprice 偏离 | factors/microprice.rs + 单测 + 挂 harness + 报告 + PR | mock 单测绿；质量报告产出 | 0, 1 |
| TICKET-3 OBI-L1/L5 | factors/book_imbalance_ml.rs 同上 | 同上 | 0, 1 |
| TICKET-4 taker 成交失衡 | factors/taker_imbalance.rs 同上 | 同上 | 0, 1 |
| TICKET-5 买卖 VWAP 偏离 | factors/vwap_spread.rs 同上 | 同上 | 0, 1 |
| TICKET-6 thin-book flag | factors/spread_state.rs 同上 | 同上 | 0, 1 |
| TICKET-7 成交强度 z | factors/trade_intensity.rs 同上 | 同上 | 0, 1 |
| TICKET-8 收尾合并 | README/CHANGELOG/文档、全量回归、合并 feat/signal-library-v2 | cargo test 全绿；6 报告齐 | 2, 3, 4, 5, 6, 7 |

执行顺序建议：T0 与 T1 并行 → T2~T7 按序逐票（也可隔票交错）→ T8。

---

## 变更记录

- 2026-12-13 初版（grill 共识：全按推荐）。

---

## 附：TICKET-2~7 验收评估结果（2026-12-13，1h BTCUSDT 真实数据）

- 数据：60 分钟 soak（100.5 msg/s 零中断），纯净评估段 53 分钟 / 12728 个 250ms 网格行
- 报告原件：docs/quality_reports/2026-12-13_signal_v2_1h_BTCUSDT.md
- horizon 注意：受 250ms 网格量化，"100ms" 实际为下一网格行（均值约 250ms），短 horizon 评估在阶段二细化

| 信号 | 100ms 命中率 | 500ms | 1s | 5s | 定性 |
|---|---|---|---|---|---|
| microprice_offset | 0.900 | 0.892 | 0.863 | 0.714 | 强方向信号 |
| obi_l5 | 0.820 | 0.810 | 0.790 | 0.676 | 良好 |
| taker_imbalance_s | 0.690 | 0.685 | 0.668 | 0.605 | 中等 |
| vwap_spread | 0.512 | 0.513 | 0.510 | 0.483 | 弱（符号级） |
| spread_z | 0.495 | 0.492 | 0.488 | 0.483 | 门控类，非方向 |
| trade_intensity_z | 0.476 | 0.476 | 0.477 | 0.489 | 门控类，非方向 |

发现与结论：

1. 一阶 microprice 偏离的符号恒等于顶档失衡符号（两者报告数值逐位一致）——microprice 的增量信息在幅值不在方向；阶段二应做幅值门控（|offset| 阈值）而非符号
2. 全部信号含费 mean PnL 均为 −15bps（恰为 taker 往返手续费）：命中率虽高但价格变动幅度小于手续费——**符号级筛选证明有预测力，可交易性需执行级回测验证（hftbacktest 阶段：maker 挂单 + 队列 + 更现实费率）**，符合 LOBFrame「可预测性≠可交易性」的预期
3. 门控类信号（spread_z / trade_intensity_z）命中率如预期在 0.5 附近，用途是配合方向信号做状态过滤，不单独评价
