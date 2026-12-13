# RustHFTSignals 高频微观结构信号库扩充研究

- 日期：2026-12-13
- 作者：3号爱马仕（研究梳理）
- 范围：为 power1588/RustHFTSignals 信号库扩充做文献检索与信号清单梳理；本文只做研究分析，不落地代码
- 数据前提：本机实测 Binance 现货公共行情镜像连通（data-stream.binance.vision），trade 约 10 条/s、bookTicker 约 42 条/s、depth20@100ms 约 10 条/s，网络时延 p50 约 144ms

---

## 1. 结论摘要

- 仓库现有 12 个因子（OFI/VPIN/价格冲击/失衡/斜率/噪声/大单/流动性/动量/zscore 等），核心缺口集中在五类：**公平价估计（micro-price 族）、多层深度结构（MLOFI/多层失衡）、被动订单流（撤单/更新失衡）、订单流持续性与主动成交结构（taker imbalance、买卖 VWAP 偏离）、衍生品维度（资金费率/OI/强平）**
- 梳理出 **20 个候选新信号**，分三个梯队：T1 纯增量计算（现有现货数据流即可，12 个）、T2 需要合约数据流（4 个）、T3 模型化/深度学习（4 个）
- 最值得先做的 5 个（性价比最高）：**micro-price 偏离、多层订单簿失衡 L1/L5、滚动 taker 成交失衡、净被动撤单 z 分数、trade-sign 自相关**——全部可用现有 bookTicker / depth20 / aggTrade 流计算，工程难度低，且在 2025-2026 年针对 Binance 的实证文献中均被验证有稳定预测力
- 主要约束：本机跨境时延 p50 约 144ms，决定了 50ms 级 horizon 信号只适合研究/回测，不适合本机实盘；实盘前需解决低延迟接入

---

## 2. 现有信号库盘点

| 模块文件 | 因子 | 类别 |
|---|---|---|
| factors/ofi.rs | 订单流不平衡 OFI | 订单流 |
| factors/corrected_ofi.rs | 修正版 OFI | 订单流 |
| factors/vpin.rs | VPIN 毒性 | 订单流毒性 |
| factors/price_impact.rs | 价格冲击（Kyle lambda） | 价格冲击 |
| factors/order_book_imbalance.rs | 订单簿失衡 | 订单簿状态 |
| factors/order_book_slope.rs | 订单簿斜率 | 订单簿状态 |
| factors/microstructure_noise.rs | 微观结构噪声 | 噪声/波动 |
| factors/large_order.rs | 大单侦测 | 订单流 |
| factors/liquidity.rs | Amihud 非流动性 | 流动性 |
| factors/momentum.rs | 动量 | 动量 |
| factors/zscore.rs | Z 分数标准化 | 统计工具 |
| signals/generator.rs | 信号生成（阈值） | 输出层 |

缺口分析：状态类因子较全，但「**公平价**」（什么价格才是对的价）、「**簿结构逐层信息**」、「**被动流（挂撤单）动力学**」、「**订单流二阶统计（持续性/条件强度）**」基本空白。

---

## 3. 检索到的关键文献

1. **Cont, Kukanov, Stoikov (2014) The Price Impact of Order Book Events**（J. Financial Econometrics）：OFI 与短期价格变动线性相关，斜率反比于深度；50ms~5min 区间均成立。https://academic.oup.com/jfec/article-abstract/12/1/47/816163
2. **Stoikov (2018) The Micro-price**：微观价 = 基于订单簿状态对未来中间价的条件期望；一阶形式即失衡加权中间价。https://web.stanford.edu/class/msande448/2021/Final_presentations/gr1.pdf
3. **Xu, Gould et al. (2019) Multi-Level Order-Flow Imbalance (MLOFI)**：OFI 向多层扩展，逐层加入都提升样本外拟合优度。https://arxiv.org/abs/1907.06230
4. **Lillo, Farmer 等 (2011-2023) 订单流持续性系列**：成交符号自相关长记忆（幂律衰减 gamma 约 0.5），高频段主要由大单拆分驱动（非羊群效应）；LMF 模型获 PRL 定量验证。https://arxiv.org/abs/1108.1632 、https://physics.aps.org/featured-article-pdf/10.1103/PhysRevLett.131.197401
5. **Zhang, Zohren, Roberts (2019) DeepLOB**：CNN+LSTM 端到端预测中间价方向；发现订单簿存在跨品种「普适特征」，模型可迁移到未见过的标的。https://arxiv.org/abs/1808.03668 （另有 Binance 数据迁移复现：https://github.com/d9nk/deeplob-project ）
6. **Deep LOB Forecasting: a microstructural guide (2024, LOBFrame)**：系统研究「可预测性 vs 可交易性」的差距——预测准确率高不等于信号可用，必须结合微观结构特性评估。https://arxiv.org/abs/2403.09267
7. **Forecasting Liquidity Withdrawal with ML (2025)**：从逐单（MBO）流构造特征面板：多档价差、顶档深度、OFI、队列失衡 QI、滚动均值/波动、add/cancel 速率；工程三件套——250ms 均匀网格重采样、分母下限防薄簿爆比、滚动统计去噪。https://arxiv.org/abs/2509.22985
8. **Explainable Patterns in Cryptocurrency Microstructure (2026)**：Binance 永续合约 5 个币种（跨市值一个数量级）、1 秒频率、CatBoost+SHAP：**同一特征库的重要性排序和 SHAP 形状跨资产高度稳定**，且闪电崩盘时段验证了逆向选择理论；特征库为：价差与相对价格、各层 OFI、买卖 VWAP 对中间价偏离。https://arxiv.org/abs/2602.00776
9. **Order-flow toxicity in cryptocurrency perpetual futures (2026, EFA)**：Binance/Bybit 永续的特征清单与结论：ob_imbalance_l1、thin_book_flag（价差大于 2 倍滚动中位数）、OFI 代理、net_passive_z_30（30 秒净被动撤单 z 分数）、更新失衡；并复证 Andersen-Bondarenko 对 VPIN 的批评（其预测力很大程度来自交易强度与波动）。https://www.sciencedirect.com/science/article/pii/S1059056026009901
10. **Edgeflow (SSRN 2026)：加密现货微观结构引擎（C++20，Binance 实时 L2）**：复合信号 = L1 订单簿失衡（权重 0.30）+ L5 订单簿失衡（0.20）+ microprice 对中间价偏离（0.20）+ 滚动窗口主动成交失衡（0.30）；50/100/250/500ms 四个 horizon 无前视验证，紧凑价差状态下 50ms 命中率高于 60%，模拟 Sharpe 超 2。https://papers.ssrn.com/sol3/papers.cfm?abstract_id=6416798
11. **加密衍生品维度（Binance 官方数据 + 实务总结）**：资金费率、OI 变化、大户多空比、taker 买卖比、强平流（forceOrder 公共流）构成与现货簿正交的信号族。https://www.binance.com/en/futures/funding-history/perpetual/trading-data
12. **加密微观结构综述 (2026)**：加密市场与传统市场共享微观结构规律，但流动性碎片化、散户占比高、监管异质；HFT 正常市况改善流动性、压力市况放大波动；结论强调需要更多 tick 级多交易所实证。https://doi.org/10.24191/jibe.v11i2.11280

---

## 4. 候选新信号清单

### 4.1 T1 梯队：现有现货数据流即可（bookTicker / depth20 / aggTrade / trade）

| # | 信号 | 定义（纯文本公式） | 输入流 | 难度 | 文献 |
|---|---|---|---|---|---|
| 1 | 微观价偏离 microprice offset | I = Qb ÷ (Qb + Qa)；micro = I × Pa + (1−I) × Pb；信号取 (micro − mid) ÷ (0.5 × spread)，即以半价差为单位 | bookTicker | 低 | Stoikov 2018；Edgeflow 权重 0.20 |
| 2 | 多层订单簿失衡 OBI-Lm | 取前 m 档（m=1/5/20）：(Σbid数量 − Σask数量) ÷ 总量；与现有顶档失衡的区别是深度加权 | depth20@100ms | 低 | DeepLOB；Edgeflow L5 权重 0.20 |
| 3 | MLOFI 多层 OFI | 对每档 m 独立按 Cont-Kukanov-Stoikov 事件规则累计 e_n，得到 M 维向量；回归系数逐层估计 | depth20@100ms | 中 | Xu et al. 2019 |
| 4 | 净被动撤单 z 分数 | 30 秒窗口被动侧（bid 档、ask 档）深度净变化，各自减均值除以滚动标准差；负值=流动性撤离 | depth20@100ms | 中 | EFA 2026 net_passive_z_30；LWI 2025 |
| 5 | 订单簿更新失衡 | 窗口内 bid 侧更新次数 − ask 侧更新次数（不含成交） | depth20@100ms | 低 | EFA 2026 ob_upd_imb |
| 6 | trade-sign 自相关 | 以 aggTrade 的 m 字段为符号序列，算滞后 1~10 的自相关与衰减幂律；高位=拆单执行进行中 | aggTrade | 低-中 | Lillo-Farmer 2011；PRL 2023 |
| 7 | 滚动 taker 成交失衡 | 窗口（5s/30s）内 taker 买入量 − taker 卖出量（按 m 字段与 q 聚合），除以总成交量 | aggTrade | 低 | Edgeflow 权重 0.30（最高权重） |
| 8 | 买卖 VWAP 偏离 | 窗口内买方成交 VWAP 与卖方成交 VWAP 之差，除以价差或中间价 | aggTrade | 低 | 加密微观结构 2026 特征库 |
| 9 | 成交强度 z 分数 | trade 计数率相对滚动均值的标准分；用于信号门控（高强度时段才启用方向信号） | trade | 低 | LWI 2025 activity rate；VPIN 批评的实证基础 |
| 10 | 价差状态 thin-book flag | 当前 spread 大于 2 倍滚动中位数置 1；配合 spread z 分数 | bookTicker | 低 | EFA 2026 ob_thin_book_flag |
| 11 | 已实现波动率与跳跃 | 1 秒收益序列：RV（平方和）与 BV（相邻项绝对值乘积和）之差为跳跃成分；RV/BV 比值入信号 | trade | 中 | Barndorff-Nielsen-Shephard 谱系 |
| 12 | 队列竞赛概率 | P(up) = (2 ÷ π) × arctan(Qb ÷ Qa)（Avellaneda-Reed-Stoikov 随机游走模型）；与失衡互补的非线性形式 | bookTicker | 低 | Avellaneda, Reed, Stoikov 2011 |

### 4.2 T2 梯队：需要合约（futures）数据流

| # | 信号 | 定义 | 输入 | 难度 | 备注 |
|---|---|---|---|---|---|
| 13 | 资金费率与基差状态 | 资金费率绝对值分位、永续对现货基差 z 分数 | fapi premiumIndex / markPrice 流 | 低 | 注意 fapi.binance.com 无公共镜像，本网络连通性需先验证 |
| 14 | OI-价格四象限 | OI 变化 × 价格变化四象限：新多建仓/空头回补/新空建仓/多头平仓 | openInterest 流 | 低 | 定位信号，低频（分钟级） |
| 15 | 大户多空比背离 | 大户持仓多空比与账户多空比的背离度 | futures data REST（5 分钟粒度） | 低 | 慢信号，做门控 |
| 16 | 强平流净方向 | forceOrder 强平流的净方向与强度（限速：每合约每秒最多 1 条） | forceOrder 流 | 中 | 样本截断，只能作情绪/压力指标 |

### 4.3 T3 梯队：模型化 / 深度学习

| # | 信号 | 定义 | 难度 | 文献 |
|---|---|---|---|---|
| 17 | 复合信号 composite alpha | 线性加权起步：L1 失衡 0.30 + L5 失衡 0.20 + microprice 偏离 0.20 + taker 失衡 0.30；再按品种滚动校准权重 | 中 | Edgeflow SSRN 2026 |
| 18 | CatBoost+SHAP 特征筛选框架 | 全特征面板 → 梯度提升树 + SHAP 排重要性；加密跨资产重要性排序稳定可复用 | 中 | 加密微观结构 2026 |
| 19 | Hawkes 自激发强度 | 订单到达/成交到达的分支比与条件强度；簇发检测 | 高 | 微观结构经典 |
| 20 | DeepLOB 式 CNN-LSTM | 100 帧簿状态快照 → CNN+LSTM 三分类（涨/平/跌）；已有 Binance 迁移复现可参考 | 高 | DeepLOB 2019；d9nk 复现 |

---

## 5. 信号-数据流-模块映射（落地建议）

- 数据流订阅建议在现有 Binance WebSocket 客户端上扩一路组合流：`btcusdt@bookTicker + btcusdt@depth20@100ms + btcusdt@aggTrade`，三条流即可支撑 T1 全部 12 个信号
- 每个新信号对应 `src/factors/<name>.rs` 新模块，接口对齐现有 Calculator 风格；microprice、OBI-Lm、taker 失衡、买卖 VWAP 偏离、thin-book 均为 O(1) 增量更新，不增加热路径开销
- 信号生成器从「单因子阈值」升级为「复合分数 + 门控」：门控用 thin-book flag 与成交强度 z 分数（低强度/宽价差时压低信号权重）
- T2 需新增 futures connector（fapi），先做连通性验证再动工

---

## 6. 工程注意事项（来自 2025-2026 文献的可复用经验）

1. **均匀网格重采样**：不规则事件流先 clock 到 250ms 网格再提特征，兼顾信息量与噪声（LWI 2025）
2. **分母下限 flooring**：所有比值型特征对分母加下限，防薄簿/冷启动爆比（LWI 2025）
3. **滚动统计去噪**：对状态类特征做滚动均值/方差标准化再入模（LWI 2025）
4. **无前视验证**：特征只用 t 时刻及之前信息；horizon 分层验证（50ms/100ms/250ms/500ms/5s）（Edgeflow）
5. **Binance WS 24 小时强制断连**：长跑采集必须带重连（仓库已有指数退避，可复用）

---

## 7. 风险与局限（本文不解决什么）

- **网络时延**：本机走镜像跨境，p50 约 144ms。文献中 50ms horizon 的高命中率是在低延迟环境取得的；本机条件下 50ms 级信号仅适合研究与回测，实盘需低延迟通道（如就近部署）。这个约束不因增加信号而消失
- **depth20@100ms 是快照流**：MLOFI/撤单类信号天然损失事件粒度（100ms 内多次变动合并）；要做逐事件需维护本地增量簿（订阅 diff depth 流），工程量上一档
- **VPIN 争议**：Andersen-Bondarenko 批评其预测力主要来自交易强度与波动——建议将 VPIN 与强度、波动因子并列使用，不单独作为方向依据（EFA 2026 复证）
- **可预测性不等于可交易**：LOBFrame 的核心结论；信号库扩充后必须经过含手续费/滑点的回测引擎检验，命中率提升不等于收益提升
- **合约数据连通性未验证**：fapi.binance.com 在本网络无镜像、实测超时，T2 全族信号在动工前需先解决接入
- **本文不解决**：执行成本建模、仓位与资金管理、多交易所价差（lead-lag）——属后续课题

---

## 8. 分阶段落地路线（建议）

1. **第一阶段（T1 低难度，6 个）**：microprice 偏离、OBI-L1/L5、taker 成交失衡、买卖 VWAP 偏离、thin-book flag、成交强度 z 分数——全部 O(1) 增量、三条现货流即可；同步进 `cargo test` 的 mock 用例
2. **第二阶段（T1 中难度，4 个）**：MLOFI、净被动撤单 z、trade-sign 自相关、RV/BV 跳跃；升级信号生成器为复合分数 + 门控（可先抄 Edgeflow 权重做冷启动，再滚动校准）
3. **第三阶段（视需求）**：T2 合约流（先验证 fapi 连通）、T3 CatBoost 特征筛选 → 视研究结论决定是否上 DeepLOB

每阶段以回测引擎跑 horizon 分层验证（100ms~5s），含手续费，验收标准建议采用「紧凑价差状态下命中率」+「扣费后模拟 Sharpe」双指标。

---

## 9. 参考文献链接汇总

- OFI 原始论文（JFEC）：https://academic.oup.com/jfec/article-abstract/12/1/47/816163
- Stoikov micro-price（Stanford 讲义）：https://web.stanford.edu/class/msande448/2021/Final_presentations/gr1.pdf
- MLOFI：https://arxiv.org/abs/1907.06230
- 订单流持续性：https://arxiv.org/abs/1108.1632 、https://physics.aps.org/featured-article-pdf/10.1103/PhysRevLett.131.197401
- DeepLOB：https://arxiv.org/abs/1808.03668 、Binance 迁移复现 https://github.com/d9nk/deeplob-project
- LOBFrame（可预测性 vs 可交易性）：https://arxiv.org/abs/2403.09267
- 流动性撤离 ML：https://arxiv.org/abs/2509.22985
- 加密微观结构可解释模式：https://arxiv.org/abs/2602.00776
- 永续订单流毒性：https://www.sciencedirect.com/science/article/pii/S1059056026009901
- Edgeflow 复合信号：https://papers.ssrn.com/sol3/papers.cfm?abstract_id=6416798
- Binance 衍生品数据：https://www.binance.com/en/futures/funding-history/perpetual/trading-data
- 加密微观结构综述：https://doi.org/10.24191/jibe.v11i2.11280
