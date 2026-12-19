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

---

## 阶段二执行计划（2026-12-13 定稿，PR #1 合并后）

前置状态：TICKET-0~7 已合并进 develop（PR #1，4269bb4）；1h 验收数据与结论已归档（docs/quality_reports/）。阶段二目标：补齐 T1 剩余信号、修复「符号同质」问题、用 hftbacktest 验证可交易性。

| 票 | 内容 | 难度 | 依赖 | 验收 |
|---|---|---|---|---|
| P2-1 订单簿更新失衡 | 5s 窗口 bid/ask 侧深度档位变动计数差（快照逐档比对） | 低 | 现有 depth20 流 | mock 单测 + 1h 报告 |
| P2-2 队列竞赛概率 | P(up) = (2/π)·arctan(Qb/Qa)，饱和非线性形式 | 低 | bookTicker | 同上 |
| P2-3 trade-sign 自相关 | 每步净成交符号序列的滞后自相关（拆单侦测近似） | 低-中 | aggTrade | 同上 |
| P2-4 RV/BV 跳跃 | 滚动已实现波动率与双幂次变差之差（跳跃占比） | 中 | trade | 同上 |
| P2-5 增量簿维护 | diff depth 流自维护本地订单簿（逐事件粒度） | 中 | diff depth（已录） | 对账 depth20 快照一致 |
| P2-6 MLOFI | 逐层 OFI 向量 + 线性回归系数 | 中 | P2-5 | 分层贡献报告 |
| P2-7 净被动撤单 z | 30s 被动侧深度净变化标准分 | 中 | P2-5 | 同 P2-1 |
| P2-8 幅值门控+复合信号 | microprice 幅值阈值门控 + Edgeflow 权重复合（L1 0.30/L5 0.20/microprice 0.20/taker 0.30） | 中 | 已有信号 | 分 horizon 命中率对比 |
| P2-9 hftbacktest 接入 | 依赖 hftbacktest 0.9.4（rust 1.91.1 已装）+ 自写 npz 转换器 | 高 | P2-5 数据 | 含费含队列模拟 PnL |
| P2-10 数据集扩充 | 24h BTCUSDT + ETHUSDT 复验 | 低 | 采集器 | 24h 报告 |

执行顺序：P2-1~4（一批，纯现有数据）→ P2-5 → P2-6/7 并行 → P2-8 → P2-10 与 P2-9 并行。
里程碑：M1 = P2-1~4 验收（今日）；M2 = 增量簿 + MLOFI/撤单（结构性升级）；M3 = hftbacktest 可交易性结论。
已知决策沿用：门控类信号不单独评价命中率；符号级报告仅证明预测力，可交易性以 hftbacktest 为准。

---

## 附：P2-1~4 验收结果（2026-12-13，M1 里程碑，同 1h 数据集）

| 信号 | 100ms 命中率 | 5s | 定性 |
|---|---|---|---|
| book_update_imbalance | 0.474 | 0.488 | 符号级弱——快照逐档比对粒度稀释了信号，事件级版本待 P2-5 增量簿 |
| queue_race_prob | 0.900 | 0.714 | 与 microprice 逐位一致（单调变换同号），幅值信息同 microprice |
| trade_sign_acf | 0.519 | 0.520 | 温和延续性信息（1h 内拆单持续性偏弱） |
| rv_jump_ratio | 0.511 | 0.513 | 门控类，符合定位 |

结论：queue_race_prob 验证了「单调变换不改变符号级评价」的方法论预期；book_update_imbalance 的弱点明确指向 P2-5（事件级增量簿）的必要性。175 个单测通过，新增 4 个 golden 断言（每步买卖笔数、深度逐档变动）。

---

## 附：P2-5 增量簿验收（2026-12-13，M2 前置）

- 交付：`src/backtest/incremental_book.rs`（Binance spot diff 协议完整实现：快照重置 / 陈旧丢弃 / 断档检测 + 快照重同步 / merge_snapshot_top 合并清洗），6/6 单测
- 对账（1h 真实数据，examples/book_reconcile.rs，按 updateId 对齐）：精确落点 100%、**top1 双侧 100%、top20 逐档 99.71%、完全一致 98.6%**（快照合并清洗生效后）；合并后 100%（构造性验证）
- 证据：docs/quality_reports/2026-12-13_book_reconcile.txt

三个关键发现：

1. **两条流系统性时序错位**：严格时点口径下 diff 全部陈旧（快照流的 lastUpdateId 恒超前于同时刻 diff 的 u）——对账与簿维护必须按 updateId 对齐，不能按接收时间
2. **WS-only 采集的固有盲区**：引导快照只给前 20 档，从未变动的深层灰尘档不可见，污染排名 3+（无清洗时逐档 93.7%，且集中在 bid 侧灰尘量级 0.0001 级）
3. **解法验证**：merge_snapshot_top 在精确落点合并（删除快照证明不存在的档、保留更深层）→ 99.71%；彻底方案为 REST 全深度快照引导（采集器增强项，列入 P2-10 附带）

P2-6（MLOFI）与 P2-7（净撤单 z）的地基就绪。

---

## 附：P2-6/7 验收结果（2026-12-13，M2 里程碑，同 1h 数据集）

| 信号 | 100ms 命中率 | 1s | 5s | 定性 |
|---|---|---|---|---|
| mlofi_l5（深档 OFI） | 0.582 | — | 0.549 | 中等，与浅层失衡族相关性低（增量信息） |
| **net_passive_z（净被动撤单）** | **0.702** | — | **0.612** | **强**——仅次于 microprice/失衡族的新独立信号族 |

- 粒度决策：MLOFI/净撤单的窗口尺度（5s/30s）≫ 250ms 网格步长，按快照档位量的网格滚动差分实现（与增量簿在此口径等价）；增量簿保留给 hftbacktest 数据转换路径（P2-9）
- 净撤单 z 的 0.70 显著高于 M1 的 book_update_imbalance（0.47）：前者用累计深度净变化（有方向语义），后者用档位变动计数（无方向语义）——与 EFA 2026 的特征筛选结论一致（净撤单入选、变动计数被剔除）
- M2 交付：P2-5（增量簿+对账）、P2-6（MLOFI）、P2-7（净撤除 z）；累计 20 个信号实现，187 单测

---

## 附：P2-8 验收结果（2026-12-13，幅值门控 + 复合信号）

| 信号 | 100ms 命中率 | 1s | 5s | n_traded@100ms | 定性 |
|---|---|---|---|---|---|
| microprice（不门控） | 0.900 | 0.863 | 0.714 | 12727 | 基准 |
| **microprice_gated_03** | **0.934** | **0.899** | — | 10608 | 门控砍 17% 交易换 +3.4pp 命中率 |
| composite_alpha（不门控） | 0.883 | 0.847 | — | 12727 | 低于最强分量 |
| **composite_gated_03** | **0.932** | **0.897** | — | 10077 | 追平 gated microprice |

结论：

1. **幅值假设证实**：1h 验收发现的「一阶微观价增量信息在幅值」成立——|offset| ≥ 0.3 门控把命中率从 0.900 提到 0.934（100ms）/ 0.899（1s），代价是 17% 的交易数。这是「更少但更好」的经典门控收益
2. **复合信号在符号级无增益**（0.883 < 0.900）：三个簿类分量符号高度相关（同号族），taker（0.69）是稀释项；组合同号相关信号无法在二值方向上超越最强分量——与「单调变换同符号」发现一脉相承。Edgeflow 复合的真实价值在幅值/置信度分级（仓位），留给 hftbacktest 执行层验证
3. 门控是阶段二信号工程的主收益来源；193 单测

---

## 附：P2-9 hftbacktest 执行级回测验收（2026-12-13，M3 里程碑）

- 交付：`scripts/jsonl_to_npz.py`（JSONL→npz 转换：EXCH|LOCAL 双标志行、快照滞后插值、对照模式）+ `hft-runner/`（独立 crate，rust 1.91.1，ConstantLatency/ProbQueueModel/TradingValueFeeModel，门控 microprice 吃单策略）
- 验收（1h BTCUSDT，taker 单边 7.5bps）：
  - **真时延组（镜像实测 28~135s 喂价延迟）：equity −1.20 USDT**（6948 笔、费用 252）——被费用磨平
  - **对照组（假想 100ms 延迟）：equity +11.56 USDT**（5853 笔、费用 213）——小幅为正（单一上行小时、净多头偏置，非统计结论）
- **M3 裁决（可交易性）**：本网络经 binance.vision 镜像的实测喂价延迟为秒到分钟级且随时段波动（下午实测 p50 从 0.3s 恶化到 8s+，长连接累积到 135s）——**数据时延是决定性约束，短 horizon 策略在本环境不可能实盘**；信号与基础设施（转换、撮合、时延/队列/费率模型）均已就绪，换低延迟数据源即可复验
- 附带发现：镜像长连接会累积滞后（1h soak 内 28→135s），且存在 ~4 分钟的随机断连（重连+REST 重引导已验证自动恢复）；24h 数据集将带此延迟档案，转换器已如实按 exch_ts=E / local_ts=recvTs 落格式
- 阶段二全部 10 票完成（P2-10 数据集仍在墙钟采集中，明日终验）

---

## 附：P2-10 中期：1h 双币同步采集与跨币复验（2026-12-13）

- 数据：BTCUSDT（397,362 条，110.5/s）与 ETHUSDT（280,132 条，77.9/s）同窗口 1h 采集（data1h/、data1h_eth/），四流全通、零坏行；E 滞后档案：BTC p50 15.0s、ETH p50 3.9s（镜像时延随币种/时段波动，内部一致性仍成立）
- **跨币复验（1s horizon 命中率，16 信号）**：

| 信号族 | BTC | ETH | 判读 |
|---|---|---|---|
| microprice / queue_race / 顶档失衡 | 0.869 | 0.849 | 稳定 |
| OBI-L5 | 0.810 | 0.809 | **逐位一致** |
| net_passive_z | 0.717 | 0.711 | 稳定 |
| mlofi_l5 | 0.586 | 0.605 | ETH 略强 |
| 门控复合 | 0.916 | 0.880 | 稳定 |
| taker_imbalance_s | 0.711 | 0.608 | **ETH 显著弱**（成交流稀疏） |
| 门控类（spread_z/intensity/acf/rv） | ~0.50 | ~0.50 | 符合定位 |

- 结论：**信号强弱排序跨币稳定**（与文献「跨资产特征重要性稳定」预期一致）——簿类/被动流类信号几乎完美迁移；taker 成交流类信号对成交密度敏感（ETH 流稀疏时退化）。策略可移植性：簿类信号可直接跨币复用，taker 类需按成交密度调窗口
- 报告：docs/quality_reports/2026-12-13_signal_v2_1h_dual_{BTCUSDT,ETHUSDT}.md
- 待办不变：24h 终验明日同刻（多时段行情覆盖）

---

## 附：P2-10 终验（2026-12-14，阶段二闭环）

- **数据集**：24h 双币（BTC 1191 万行 / 3.7GB、ETH 832 万行 / 2.8GB，零坏行，137.8/96.2 msg/s）；E 滞后档案：夜间 p50 0.38~0.50s、白天长尾 p90 48s/14s——镜像时延随时段波动已完整记录
- **16 信号 24h 质量报告（n_labeled@1s = 34.6 万/币）**：
  - 门控 microprice **0.947**（BTC）/ 0.941（ETH）@100ms——比 1h 样本更高
  - 净撤单 z 0.752 / 0.750；OBI-L5 0.862 / 0.861；MLOFI 0.620 / 0.621；microprice 0.921 / 0.913
  - **跨币一致性极强**（多对信号差 <0.01），信号排序与 1h 一致
- **24h 执行级回测（hftbacktest，taker 7.5bps 双边，10ms 订单时延）**：真时延组 equity **+265 USDT**（184,604 笔）；对照组（100ms 喂价）**+499 USDT**
- 诚实警示：订单时延 10ms 偏乐观、快照交易所时刻为近似插值、无部分成交、单日样本含单边行情——经济性确认需直连数据源复验
- harness 性能修复：horizon 标签 O(n²)→二分 O(n log n)（24h 数据必需）
- **阶段二（P2-1~10）正式闭环**。后续进入 backlog 择优：T2 合约族 / T3 模型化 / 低延迟数据源

---

## 附：本地指标计算验证（2026-12-14，AWS 前置验收）

定位共识：本地只做指标计算验证，执行级最终验证在 AWS 服务器。验证套件 `scripts/verify_local.sh`（传采集 JSONL 即可复跑）：

1. **全量测试 194/194**（lib 193 + mock WS 集成 1）——首次全绿，顺手修复 6 项存量问题（示例 E0433×4、ofi_demo reset()、redis StreamExt、large_order 阈值复制错误、vpin 旧语义断言、redis 环境敏感断言、WS 客户端缺 Host 头）
2. **确定性**：同数据两次评估 MD5 一致
3. **性能**：16 信号 0.59µs/行，单核 168 万行/s（250ms 网格需求 4 行/s，余量 42 万倍）
4. **数值交叉校验**：5 个公式型因子与独立 Python 实现逐值吻合（1e-9）

已知无害现象：短窗口修剪的 1e-12 级负体积浮点残差（被下限守卫兜住）。证据：docs/quality_reports/2026-12-14_local_verification.txt

### 本地验证深化（2026-12-14 晚）

- 交叉校验升级为**全信号全序列**：15 信号（含滚动状态型）× 全行复算，Python 独立实现精确复刻 Rust 滚动语义（含样本方差 n−1、空深度回退顶档）
- 三个数据集全过：BTC 1h 10,812 行 / ETH 1h 14,385 行 / 24h 时段 14,397 行，无 NaN/Inf
- 高频指标计算验证至此完备：单测（194）+ 确定性 + 吞吐 + 逐值交叉，覆盖公式、滚动状态、守卫语义三层

---

## 附：T3 Alpha 研究首批结果（2026-12-14，CatBoost + SHAP）

- 方法：24h 双币特征面板（各 34.6 万行、25 特征），未来中间价方向标签（1s/5s horizon、0.5×spread 阈值、flat 剔除），时间切分 70/30 无前视，CatBoost 600×depth6，SHAP 重要性 + 跨资产迁移（复现加密微观结构 2026 的方法与「普适特征」假设）
- **AUC 结果**：

| horizon | BTC OOS | ETH OOS | BTC→ETH | ETH→BTC |
|---|---|---|---|---|
| 1s | 0.8640 | 0.8800 | 0.8568 | **0.9075** |
| 5s | 0.6596 | 0.6777 | 0.6915 | 0.7455 |

- **核心发现**：跨资产迁移 AUC ≈ 同资产 OOS（ETH→BTC 甚至高于 BTC 自身）——「普适特征」假设获得本仓实测支持，模型可跨币迁移而几乎不损失预测力
- SHAP 重要性：1s 主导族 = 顶档失衡/microprice/queue_race（与单信号排序一致）；rv_jump 与 net_passive 在 1s/5s 均入前十；跨资产排序 Spearman 0.777（1s）/ 0.872（5s）
- 报告：飞书 https://tcn7swgvyyvm.feishu.cn/docx/XrFldw14ao3wrNxVMt0ck4Dinad ；本地 docs/quality_reports/2026-12-14_alpha_research.md；脚本 scripts/alpha_research.py
- 诚实警示：AUC 非 PnL（未含费用/执行）；None→0 填充；单日样本；面板含镜像时延档案（内部一致）
- T3 后续：概率阈值门控（把 AUC 转成选择性交易信号）、Hawkes、DeepLOB

---

## 附：T3 概率门控与执行级复验（2026-12-14 晚）

- 门控单调性（1s）：BTC OOS p≥0.80 → 89.1% 命中（57.3% 覆盖）、p≥0.90 → 93.2%；ETH 迁移 p≥0.90 → 90.6%——CatBoost 置信度校准良好，门控即「更少但更好」
- 执行级（hftbacktest 信号模式，taker 7.5bps，OOS 7.2h）：gate 0.30 equity **+169.90**（87,850 笔）；gate 0.40 +121.92
- **延迟敏感性**：信号 +30s 平移 → −3.17（利润全灭）；+60s → +14.56（噪声级）——1s 级 alpha 在 30 秒陈旧度内完全腐坏
- **方法论发现**：ML 信号模式（外部墙钟信号 + 交易所侧成交）对喂价时延不敏感，等价「即时计算」乐观口径；与 microprice 基线（真时延口径，本地簿驱动）不可直接对比。诚实结论：ML 信号的经济价值需低延迟信号通路（AWS+直连）才能兑现，本地验证到此为止
- 工具：scripts/alpha_gating.py（门控表+信号导出）、hft-runner 信号模式（第 10 参数信号文件）
- 证据：docs/quality_reports/2026-12-14_ml_gating_execution.txt、2026-12-14_alpha_gating.md

---

## 附：T3 置信度仓位分级实验（2026-12-14 晚）

- P2-8 遗留假设「复合/模型信号的真实价值在幅值分级（仓位）」的执行层裁决：**不支持（本结构内）**
- 数据（OOS 7.2h，信号模式，taker 7.5bps）：gate 0.20 fixed +187.45 > linear +180.66 > quad +165.80；gate 0.30 同序——分级一致降低 equity
- 机制：仓位饱和动力学——固定量快速打满 ±0.01 上限后全程满仓吃趋势；分级量使平均仓位滞后信号。费率无规模效应，分级只改暴露节奏
- 附带发现：gate 0.20（多交易）优于 0.30（趋势日）
- 适用边界：限于「taker + 仓位上限 + 趋势日」结构；分级的预期价值场景（maker/做市/多信号组合）留 AWS 阶段验证
- 证据：docs/quality_reports/2026-12-14_confidence_sizing.txt；hft-runner 第 11 参数 sizing（fixed/linear/quad）

---

## 附：T3-3 Hawkes 自激发流失衡（2026-12-15）

- 新因子 hawkes_flow：买卖到达指数核（τ=2000ms）失衡 ∈ (−1,1)，一阶核近似（MLE 分支比估计留后续）
- 24h 双币：BTC 0.738@100ms / 0.697@1s；ETH 0.720 / 0.673——跨币稳定，中坚梯队
- 正交性研究（Spearman，1h）：hawkes×taker_s ρ=+0.755（增量=时序记忆结构）；簿族冗余簇确认（microprice≡queue_race≡top_imbalance ρ=1.000、composite 0.92、obi_l5 0.87）——ML 面板可降维去重
- 定位裁决：作为 ML 特征面板特征（taker 类增强），非独立信号
- 验证：196/196 单测、16 信号全序列 Rust/Python 交叉校验一致
- 证据：docs/quality_reports/2026-12-15_hawkes_factor.txt、2026-12-15_factor_orthogonality.md、2026-12-15_hawkes_24h_{BTCUSDT,ETHUSDT}.md

---

## 附：T3-4 模型时延预算研究（2026-12-15）

- 用户关注点裁决：高频场景下模型训练/推理耗时的适配性
- 结果表（24h BTC 面板 26 特征，1s horizon）：CatBoost 600×6 训练 3.1s / OOS 0.8651 / 迁移 0.8218 / 推理 p50 36µs；CatBoost 100×4 0.4s / 0.8660 / **0.8780** / 35µs；纯 numpy 逻辑回归 0.4s / 0.8580 / 0.8624 / 5µs（±8 截断数值稳定版）
- 裁决一：**模型不是时延瓶颈**——36µs 对 250ms 网格预算占用 0.014%，训练秒级可滚动重训
- 裁决二：**减配反而更优**——100×4 迁移 AUC 0.878 > 600×6 的 0.822（深树过拟合）；线性模型仅低 0.8pp（特征近线性）
- 生产推荐：CatBoost 100×4（或 200×4），逻辑回归作最小降级路径；真正时延风险在信号通路 IPC 与总时延（+30s 利润全灭的既有结论），AWS 阶段优先解决通路
- 证据：docs/quality_reports/2026-12-15_model_latency.md；工具 scripts/model_latency_study.py

---

## 附：T5-1 市场状态识别与策略适配（2026-12-15）

- 用户需求：模型判断震荡/上涨/下跌状态，趋势来时主动建方向敞口、降逆选择
- 状态定义：Kaufman 效率比 ER（尾随、无前视），W=60~300s，thr=0.3；趋势占比 6~24%（随 W），持续性 79~89%
- 裁决一：当前状态可直接观测（尾随 ER），无需模型；模型价值仅在转移提前预测
- 裁决二（负结果）：26 微观结构特征预测 300s 前瞻状态——趋势类精确率 <4%，不如 persistence 基线；快特征不含慢状态信息
- 裁决三（逆选择前提不成立）：分钟级趋势态中逆势模型单命中持平或更好（W=60s：89.7% vs 88.4%）——1s 信号层是均值回归计时，趋势段提供回撤入场；执行级逆势压制 187.45 → 183.99（无增益）
- 裁决四（W=300s 顺势单 71.2%）：尾随标签亮起后再顺势进场 = 晚入场（趋势衰竭）
- 正确集成 = 双层组合：慢层（可观测 regime）定方向基线敞口与持有；快层（1s 信号）做入场计时——hft-runner 加 regime 偏置参数为下一 ticket
- 数据限制：单日、震荡为主，统计功效不足，需多日采集复验
- 证据：docs/quality_reports/2026-12-15_regime_study.md；工具 scripts/regime_study.py、regime_gate_signals.py

---

## 附：T5-2 双层组合执行实验（2026-12-15 晚）

- 结构：慢层尾随 ER 状态（趋势态主动建方向基线敞口 bias=0.005）+ 快层 1s 信号叠加；hft-runner 第 12/13 参数（regime 文件 + 偏置量）
- 结果（OOS 7.2h，gate 0.20）：基线 +187.45（114,890 笔）> 双层 W=120s +174.28 > 双层 W=60s +154.54（261,094 笔、费用 ×2.3）
- 负结果归因：偏置层与回撤计时的信号层互搏——趋势中快层回撤入场、偏置层卖回，churn 消耗趋势收益；**趋势敞口已是现有设计的涌现属性**（仓位饱和钉死在趋势方向）
- 规律确认：7.5bps taker 下，一切「增加交易次数」的叠加（仓位分级/regime 门控/regime 偏置）均输给简单基线（本日）
- regime 层真正用武：maker 执行、频繁翻仓震荡日、长 horizon——超出单日数据，归 AWS 多日阶段
- 证据：docs/quality_reports/2026-12-15_two_layer_execution.txt；工具 scripts/export_regime_series.py、hft-runner 双层参数

---

## 附：T6 执行级费后口径修正 + maker 实验（2026-12-15 深夜）【重要修正】

- 口径错误纠正：hftbacktest balance 列不含手续费（实验判定：taker 费 0 与 7.5bps 两跑 balance 逐位相同）；此前执行级 equity 均为费前毛利，统一改为净 equity = balance + 仓位×价 − fee
- 净口径（OOS 7.2h，gate 0.20）：taker 7.5bps 净 −3,908.85（毛 +187.45/费 4,096）；taker 0 净 +187.45；maker 0 真时延 −49.35；maker 0 低时延(100ms) 净 −25.17（毛利本身 −7.73，逆选择）；maker 7.5bps 低时延 −100.13
- 裁决：taker 毛利真实（0.45bp/边）但任何正费率吞噬之；maker 毛利为负（成交即被穿过），费率归零也救不回；与 M3 原始「被费用磨平」结论一致，此前 T3-T5 报告的正 equity 系口径错误
- 相对比较结论（gate/分级/双层同费率对照组）不受影响
- 盈利必要条件：毛收益率 ≥ 每边费率×2 或费率 ≤ ~0.4bp + 低时延通路——AWS 阶段目标，先查真实费率结构
- 证据：docs/quality_reports/2026-12-15_fee_correction_maker.txt

---

## 附：T8 预测能力研究（2026-12-16）

- 多 horizon AUC 衰减曲线：0.978@250ms → 0.934@500ms → 0.866@1s → 0.784@2s → 0.672@5s → 0.611@10s（全程显著优于随机，单调衰减）
- 消融：剔 4 个冗余簇成员（LEAN-22）全 horizon 零损失（Δ≤0.003）——面板可安全去重
- 时序增强：滞后收益/滞后信号特征零增量（Δ≤0.001）——现有特征已含短周期信息
- **最重要发现：26 特征 CatBoost 与 microprice 偏移单特征在全部 horizon 打平（差 ±0.004）**——全部预测力集中于顶档簿失衡单一信息源、完全线性可提取；模型无增量，是 microprice 的重新打包
- 次要：短动量 250ms 有真实信号（0.786）；taker 流类弱（0.62~0.69）
- 增量方向裁决：不是更多特征/更深模型，而是更长持仓周期+低费率、未见信息源（fapi 合约族，被网络阻断）、通路降时延
- 证据：docs/quality_reports/2026-12-16_prediction_study.md；云文档 YpPhdgk57o4NAJxWQF6cYf0Vnbb

---

## 附：调研：趋势敞口 × 高频做市摆单（2026-12-16）

- 结论：结构成立（业界标准 skew_inv + skew_sig 报价、nautilus 参考实现、Cartea-Wang/Fodra-Barros 学术解）；但稳定盈利的经验边界清晰——Hyperliquid 1.48 亿 maker 填单实测费前 −0.5bp@60s/费后 −2.0bp；CEX 实测净 −1bp/fill
- 关键警示（泄漏论文）：signal skew 暴露预测，完美漂移信号对 dealer 可能为零——趋势敞口应做进库存/目标仓位而非报价偏移（修正 T5-2 的设计路径）
- 与本机互证：maker v1 毛利 −0.63bp/fill ≈ HYV −0.5bp；OBI 区分填单质量 0.5bp ≈ T8 顶档失衡单源结论
- 判定：Binance 现货 7.5bps maker 下直接不可行；0/返佣费率 + 双边库存偏移 + OBI 填单门控（对手盘识别：清算对手 +2bp@1s）+ post-only 护栏 = 唯一有正期望假设组合，AWS 阶段最小验证项
- 8 个外部来源逐句引用并附原文证据（grounded-citations 流程）；云文档 SHXLdV93loePbVxPnT5cMhvInwg
- 证据：docs/quality_reports/2026-12-16_trend_mm_research.md

---

## 附：毒流识别与无毒流捕获方案（2026-12-16）

- 毒流判定基准 = markout；分类六类（延迟套利/知情流/剥头皮/掉期套利/协调对冲/薄市场大单），多数零售流无毒
- 「快就是钱」= 传播链竞速（7 步：feed→接收→决策→发单→校验→入簿）；非 colo 打不赢直接竞速但可赢跨所 lead-lag 窗口
- 三层防御：事前门控（VPIN 体钟失衡新增模块 + 既有 obi/hawkes/net_passive_z）+ 事中撤单竞速（跨所信号）+ 事后逐笔 markout 在线校准
- 吃无毒流四手段：清算对手时机（+2bp@1s）、OBI 同侧挂单、队列深一档 join、流分割定价
- 方向性信息全放库存端（skew_inv），signal skew 最小化（防泄漏）
- 落地路径五步（VPIN 模块→markout 标注器→状态机回测→跨所 lead-lag→0/返佣市场选型）；方案未实施，增益引用外部经验常数
- 9 个外部来源逐句引用附原文证据；云文档 OrDzdYzEjoSzc7xW0gJc3PL8nxN
- 证据：docs/quality_reports/2026-12-16_toxic_flow_defense.md

---

## 附：信号库拓展规划（Aperiodic 论文精炼，2026-12-18）

- 论文：Szemerey & Szulyovszky（Aperiodic 2026-12）195 指标 × 5min~20d，Romano-Wolf 校正
- 三重互证：顶档失衡最强（t=21.4）↔ T8 单源结论；0.77bp/5min < 点差往返 0.92bp ↔ T7 天花板；净 taker 买 t=−7.5 反转 ↔ A3 逆流优
- 新增第一梯队：成交游程失衡（本地可做）、OI/资金费率/基差（AWS fapi）、簿时间平均反号变体（本地）
- 方法论补课：harness 加多重检验校正（既有 17×6×2=204 检验未校正，t 值膨胀 ~3 倍风险）
- VPIN 外部佐证：论文注明厂商毒性列全空
- 票序 C1~C6 并入 SPEC_MAKER_V2，C1-C3 本地与 AWS 等待期并行
- 云文档 KTesdbhrBo3Ss5xV7gvcQs0tnld；证据 docs/quality_reports/2026-12-18_signal_expansion_plan.md

---

## 附：C 组信号落地与验收（2026-12-18）

- 新增 6 因子：trade_run（游程失衡）、book_slow_ema（簿慢 EMA）、kyle_lambda（λ 代理 ρ）、amihud、large_trade_reversal、impact_asymmetry——212/212 测试
- 24h 现货验收：短 horizon 全部无信号（0.48~0.53）；**book_slow_ema 长 horizon 弱复现论文「时间平均簿」发现（30min 0.552 / 2h 0.569，反超 microprice 0.521）**——唯一并入 ML 面板的新信号（horizon 互补）
- 其余 5 个保留为因子待 AWS 多日复验（论文域是跨合约 60 日 z 分数 5min+ bar，与单日网格不同域）；2h 标签受单日趋势支配仅方向性参考
- signal_eval_demo 支持 SIGNAL_EVAL_HORIZONS 环境变量（长 horizon 评估解锁）
- 证据：docs/quality_reports/2026-12-18_c_signals_verdict.txt、*_24h_BTCUSDT.md、*_long_horizon.md

---

## 附：C3 多重检验校正（2026-12-18）

- 方法：Romano-Wolf max-stat，null = 标签循环平移（offset≥2h，破坏信号-标签对齐、保留标签自相关与跨检验相关结构），B=500，单步保守版
- 家族临界值 **10.26**（naive 1.96 的 5.2 倍）；naive |t|>1.96 共 47 个 → 校正后存活 **42 个**
- 幸存者全部是簿失衡族（microprice_gated/offset/queue_race/top_imbalance/composite/obi_l5，t 171~234）——**T8「单源集中」结论经正式多重检验校正后依然成立**（不是假阳性家族）
- 被裁 5 个 = 边缘信号（vpin/hawkes/taker 族部分 horizon）
- 方法学记录（诚实）：首版「联合重采样」不构成 null——真实预测力（t≈233）被保留进临界值（239→0 幸存的假结论），已废弃并写入报告；正确做法是 null 施加（标签平移）
- 工具：scripts/multiple_testing.py；证据：docs/quality_reports/2026-12-18_multiple_testing.md

---

## 附：C5 前置——费率与基差本地历史分析（2026-12-18）

- 数据可得性矩阵：fundingRate（月度）✅ / markPriceKlines 1m ✅ / klines ✅ / raw trades ✅ / bookDepth(1s) ✅；OI 历史 ❌、强平历史 ❌（AWS 录制补）
- 结构：费率 91.1% 为正、均值 0.0049%/8h（日化 0.015%）；基差(mark−last) 中位 0.2bp、AR(1) ρ=0.02 近白噪声
- 预测力（单合约简化口径）：费率 t=+0.09/−0.19、基差 t=−0.26/+1.81——均无（与论文「费率非最强列、OI 才是幸存者」一致）
- **B3 口径修正**：LinearAsset 不模拟资金费 → B4 净期望需补 funding carry（平均净敞口 × 0.015%/日，净空头有利）
- 工具 scripts/funding_analysis.py；数据 data_perp/（gitignore）

---

## 附：T12 通道证词一致性与矛盾研究（Astra 测谎方式映射，2026-12-18）

- 灵感：GPT-6.3 Astra 测谎演示的方法论（多通道同步追踪 + 交叉反向核对 + 克制弃权）——检索确认其公开拆解后映射
- 结构：簿（5 信号）/流（6 信号）/动量（1s 收益）三通道证词，一致度 = 证词均值；microprice 为基础方向
- 主要发现：**一致度对命中率强条件分解**（同向 0.873/中性 0.785/反向 0.623@1s，基线 0.837——反向桶 −21pp）；弃权臂 +3.3~+5.2pp（覆盖 49%~12%）；反向臂不对称（价格↔簿矛盾顺簿 0.695 可用，顺流 0.442 低于硬币）
- 负结果：矛盾度不是状态变量（与未来波动相关 +0.04，与 ER regime 无分离）
- 工具 scripts/consensus_study.py；证据 docs/quality_reports/2026-12-18_consensus_study.md
