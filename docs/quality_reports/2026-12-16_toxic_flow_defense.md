# 毒流识别与无毒流捕获：maker 操作方案

**日期**：2026-12-16 · **性质**：方案设计（外部证据 × 本机信号库映射，未实施）

## 结论（4 行）

1. 毒流判定基准是 **markout**：填单后 mid 对你不利的移动幅度；毒流按来源分六类（延迟套利、知情/新闻流、HFT 剥头皮、掉期套利、协调对冲、薄市场大单），**多数零售流无毒**[2]。
2. 「快就是钱」= **传播链竞速**：价格变化要经过 7 步才变成对手打你挂单的动作（feed 发布→接收→决策→发单→校验→入簿），每步都是时延，**快方在这条链上近乎先知**[1]——你能否撤单，取决于你的「信号→撤单到达」是否快过对手的「信号→进攻单到达」。
3. 对非 colo 的我们（AWS 到交易所几~几十 ms），**赢不了对 colo 玩家的直接竞速，但能赢「跨所 lead-lag」竞速**：领先所（BTC 主导市场）价格变化传播到本所需要时间窗，这个窗口够用[1]。
4. 操作方案 = **三层防御**：事前门控（毒流概率高就不挂/只挂一侧/拉宽）+ 事中撤单竞速（跨所信号 + 时延预算管理）+ 事后在线校准（逐笔 markout 标注回流训练门控阈值）。

---

## 一、毒流是什么（判定基准）

- **定义**：持续在成交价上赚钱（即把提供流动性的一方选为输家）的订单流[2]。可操作度量 = markout：你的 fill 之后 1/5/30/60s，mid 相对你成交方向移动了多少 bp。
- **分类与对手**（谁在赢你的钱）[2]：延迟（陈旧报价）套利、知情/新闻流、超短剥头皮、掉期套利、跨账户协调对冲、薄市场大单；零售流大部分无毒。
- **结构性事实**：逆选择集中在簿顶——最优买/卖价最先被 pick off[8]；挂得越靠外（更深），单次毒流伤害越小但成交率也越低（队列价值权衡[8]）。
- **经验常数**（HYV 1.48 亿 fill）：平均 maker fill 费前 −0.5bp@60s；最优 OBI 桶比最差桶好 0.5bp；清算对手单 +2.0bp@1s[5]——**门控与对手盘分类就是把均值拉正的全部手段**。

## 二、「快就是钱」的机制拆解

传播链（以跨所套利者打你在 B 所的挂单为例）[1]：

```
A 所价格变化 → A 所 WS 发布 → 你接收 → 你的决策逻辑 → 发撤单到 B 所
                                          ↕ 同一条链，另一侧是：对手发进攻单到 B 所
B 所校验 → 入簿（先到先成交）
```

- **竞速窗口** = 对手链路总时延 − 你的链路总时延。你快 → 撤单先入簿 → 对手扑空；你慢 → 被打。
- 极限玩家用 colocation/微波链把每一步压到 µs 级，「近乎先知」[1]。
- **我们的现实**：AWS 到币所网络 RTT 几~几十 ms——对 colo 直接竞速必输；但**跨所传播窗**（BTC 价格从主导所传导到目标所要几百 ms~秒级）内，AWS 级速度足够完成「收到领先所信号→撤单」的动作[1]。配合本机既有证据：+30s 信号延迟即利润全灭——通路时延是第一杠杆。

## 三、毒流检测信号（映射到本机 16 信号库 + 2 个新增）

| 层 | 信号 | 本机对应 | 证据/依据 |
|---|---|---|---|
| 事前·流 | **VPIN**（体钟失衡：固定成交量桶内的方向失衡滚动均值） | **新增模块**（trade tape 已录，aggTrade 流可直接算） | 体钟比时间钟更早暴露知情流[3][4] |
| 事前·流 | 成交簇发/到达强度 | `trade_intensity_z`、`hawkes_flow`（已实现） | 簇发=知情流拆单的指纹 |
| 事前·簿 | 簿失衡（方向压力） | `obi_l5`、`top_imbalance`（已实现） | 最优/最差 OBI 桶差 0.5bp[5] |
| 事前·簿 | 被动撤单潮（毒性前兆） | `net_passive_z`（已实现） | 挂单方在毒流前先跑 |
| 事前·簿 | 簿更新不对称/队列竞争 | `book_update_imbalance`、`queue_race`（已实现） | 队列动态先于成交[8] |
| 事前·微观价 | 报价失衡 | `microprice_offset`（已实现，全预测力所在） | T8 实证 |
| 事中·跨所 | **领先所 lead-lag**（Binance↔其它所价差/领先回归） | **新增模块**（需第二所行情流） | 传播链窗口[1] |
| 事后 | **逐笔 markout 标注** | **新增模块**（harness 已有 markout 评估逻辑可复用） | 判定基准本身[1][5] |

## 四、操作方案（报价状态机）

```
T(t) = 毒性分（0~1）= f(VPIN, obi_l5 方向一致性, hawkes 簇发, net_passive_z, spread_z)
L(t) = 跨所领先信号（-1/0/+1，领先所价格变化超过阈值）

每步（≤25ms 决策周期）：
  1. 计算 T、L 与目标仓位（趋势/库存偏移给出的 skew_inv）[7]
  2. 报价模式选择：
     T 低 且 L=0  → 双边挂 touch（正常收点差）
     T 低 且 L≠0  → 只挂 L 同侧（顺领先方向吃无毒回补流）
     T 中         → 拉宽 1~2 tick（点差收入覆盖预期逆选择）
     T 高 或 L 强反向 → 全撤 + 等待冷却（毒流窗口）
  3. 所有挂单 post-only 护栏（陈旧报价强穿 52.9% 的教训）
  4. 每次 fill 记录 markout（1s/60s 双口径）→ 按周回流校准 T 的阈值与权重
  5. 库存偏移做进报价中枢（skew_inv），信号只做门控不做偏移（防泄漏[6]）
```

设计要点（prose 版）：库存偏移（skew_inv）做进报价中枢、信号偏移（skew_sig）最小化甚至为零——业界标准结构允许两者并存[7]，但泄漏论文的教训是 signal skew 暴露预测、inventory skew 不泄漏[6]，故本方案把方向性信息全部放进库存端。

**吃到无毒流的四个手段**（按预期贡献排序）——同一思想的机构版是经纪商用毒流预测对每笔收到的单决定 internalise（自己吸收）还是 externalise（转出去）[9]：
1. **对手盘时机**：清算级单流 +2.0bp@1s[5]——监测强平候选（价格快速逼近常见杠杆清算簇）时段主动加宽报价
2. **OBI 同侧挂单**：簿压力同侧挂单 = 接对向回补流（HYV 最优桶证据[5]）
3. **队列位置**：不与顶档逆选择正面硬刚[8]——join 深一档（点差半价 + 队列保护），代价是成交率
4. **流分割**：把对手分类为机构/零售/清算（成交量指纹、时间模式）分别定价[1][2]

## 五、本机落地路径（AWS 阶段）

| 步骤 | 内容 | 前置 |
|---|---|---|
| 1 | VPIN 模块（Rust，aggTrade 体钟桶化，滚动失衡） | 已有 trade tape；无依赖 |
| 2 | markout 标注器（fill→1s/60s mid 移动） | 复用 harness 标签逻辑 |
| 3 | 状态机 + T 分数离线回测（24h 数据先验证门控增益） | hft-runner maker 模式已具备 |
| 4 | 跨所 lead-lag（需第二所行情） | AWS + 双 WS 通路 |
| 5 | 0/返佣市场选型（Hyperliquid/BitMEX 型） | 费率结构确认 |

## 六、它不解决什么（边界）

- 状态机不能对 colo 玩家的直接竞速提供防护——那类毒流只能靠「不在场」（事前门控）与拉宽点差吸收，损失不为零
- 单日 24h 数据不足以校准 T 阈值（OOS 功效不足，既有结论）；需要多日+多市场
- 清算流 +2bp 只在特定市场结构（perp 的强平瀑布）存在，现货没有
- 本方案未实施；所有信号增益引用的是外部经验常数与本机既有实验，真实增益待回测

## Sources

[1] https://machow.ski/posts/markouts_and_adverse_selection — machow.ski：逆选择与 Markouts（传播链/撤单/流分割）
    > "Each of these steps incurs latency, and a large part of the market making game is optimising your stack, colocating your servers, or even setting up direct microwave links in order to shave milliseconds, microseconds, (or in more extreme cases) nanoseconds, off of each and every one of these steps."
    > "Price changes on exchange A Price change is published on exchange A WebSocket feed Participant receives price update on their system Participant runs business logic to understand the change, and make a decision Participant sends an order to exchange B"
[2] https://fintrixmarkets.com/en/trading-academy/behind-the-screen/types-of-toxic-flow — Fintrix：毒流类型学（延迟套利/知情流/协调对冲等）
    > "Latency (stale-quote) arbitrage Seeing a price change before the quote updates Whoever filled at the old price Last look, latency floors, routing away"
    > "Most retail flow is not toxic."
[3] https://vike.io/docs/trader/orderflow/vpin — vike.io：VPIN 体钟失衡 estimator 文档
    > "fixed-volume buckets, the per-bucket imbalance, the rolling window"
[4] https://mczielinski.github.io/ob-analytics/tutorial/06_flow_toxicity — ob-analytics：Trades and flow toxicity 教程
    > "Trade imbalance: the direction of the flow VPIN: imbalance on a volume clock Kyle"
[5] https://hyvprotocol.com/blog/hyperliquid-market-making-order-book-imbalance.html — HYV：1.48 亿 maker fill 实测（OBI 区分/清算对手）
    > "Best order-book imbalance bucket about 0.5 bps better than the worst at 60 s"
    > "Fills against liquidations +2.0 bps at 1 s before fees"
[6] https://aiquantforge.com/articles/market-making-and-informed-trading-leakage-of-information-and-adverse-selection — Cartea 泄漏论文分析：signal skew 暴露预测
    > "Signal skew gives away the forecast. Inventory skew can slow the informed trader without giving him the signal."
[7] https://quantmemo.com/concepts/market-making-with-alpha — QuantMemo：库存偏移+信号偏移报价结构
    > "bid = mid - spread/2 + skew_inv + skew_sig, offer = mid + spread/2 + skew_inv +"
[8] https://papers.ssrn.com/sol3/Delivery.cfm/6322361.pdf?abstractid=6322361&mirid=1 — SSRN 队列强化学习论文：逆选择集中于簿顶
[9] https://www.tandfonline.com/doi/full/10.1080/14697688.2026.2619539 — Quantitative Finance：Detecting toxic flow（internalise/externalise）
