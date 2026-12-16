# 调研：长周期趋势敞口 × 高频做市摆单，能否稳定盈利

**日期**：2026-12-16 · **性质**：可行性调研（未实施）· **结论先行**

## 结论（5 行）

1. **结构上成立**：「趋势方向 + 摆单」是成熟的策略族——业界标准报价公式 `bid = mid − spread/2 + skew_inv + skew_sig`（库存偏移 + 信号偏移同时存在）[5]，开源框架（nautilus_trader）有现成参考实现[8]。学术上有 Cartea-Wang「α信号做市」[7] 与 Fodra-Barros「方向性做市」[1] 的最优控制解。
2. **但「稳定盈利」的经验边界极其清晰**：两份独立大样本实测显示普通 maker 填单的净经济为**负**——Hyperliquid 1.48 亿次 maker 填单，费前 −0.5bp@60s、费后 −2.0bp[4]；CEX perp 实测 markout −1~−2bp vs 返佣 +0.5bp，净 −1bp[3]。
3. **决定盈亏的不是趋势信号，而是三个数量级条件**：费率（0 或返佣）、markout 结构（填单后的对手盘识别）、信号进入方式（库存偏移而非报价偏移——后者会泄漏预测）[2]。
4. **与我们本地实验独立互证**：本机 maker v1 毛利 −0.63bp/fill ≈ HYV 的 −0.5bp@60s；「OBI 信号区分好坏填单 0.5bp」[4] 与 T8 发现（全部预测力集中于顶档失衡单一信息源）惊人一致。
5. **判定：有条件可行——在 Binance 现货 7.5bps maker 费率下不可行（直接死刑）；在 0/返佣费率 + 低时延 + 双边库存偏移实现下，是值得 AWS 阶段验证的方向，但外部证据表明平均填单仍为负，需要对手盘识别（OBI 门控 / 清算流 +2bp[4]）把它拉正。**

## 机制表：每个失败模式由谁解决

| 失败模式（当前状态） | 文献/实证机制 | 解决程度 |
|---|---|---|
| taker 路径：费 22 倍于毛利（本机实测） | 摆单赚点差 + 0/返佣费率（BitMEX 型 +2.5bp 返佣→被动进出平均 +2bp/仓位[6]） | **费率是先决条件** |
| maker 单边被动：逆选择毛利 −0.63bp（本机） | 双边报价 + 库存偏移让逆向流自己均衡仓位[5][8] | 部分（结构性缓解） |
| 挂单即被穿过（本机强穿 52.9%） | 低时延 + post-only 护栏 | 工程项（AWS） |
| 趋势来了仓位不跟随（T5-2 负结果） | 趋势信号以**目标仓位/库存偏移**形式进入，而非门控 1s 信号[1][5] | 修正了我们的 T5-2 设计（当时用 taker 补敞口=错误路径） |
| 信号被知情者反制 | **signal skew 泄漏预测：完美漂移信号对 dealer 可能价值为零；inventory skew 不泄漏**[2] | 关键警示：趋势敞口做进库存、不滑报价 |
| 普通填单净 −1~−2bp（外部实测） | 对手盘识别：最优 OBI 桶比最差桶好 0.5bp；清算对手单 +2.0bp@1s[4]；信号条件化把可平仓清算占比提到 97%[6] | **这是真正把均值拉正的 α** |

## 数量级汇总（外部实测 vs 本机）

| 量 | 来源 | 数值 |
|---|---|---|
| Hyperliquid 平均 maker fill markout（费前） | 148M 填单，157 天，6 个 perp[4] | +0.17bp@1s → **−0.5bp@60s** |
| 同上，1.5bp maker 费后 | [4] | **−2.0bp/fill** |
| CEX perp 实测 markout vs 返佣 | 几百次填单多时段[3] | −1~−2bp vs +0.5bp → **净 −1bp** |
| OBI 信号对填单质量的分离度 | [4] | **~0.5bp**（最好桶 vs 最差桶@60s） |
| 清算对手填单（费前） | [4] | **+2.0bp@1s** |
| BitMEX 型返佣下的仓位净利 | 从业者估算[6] | +2bp+/仓位（被动进出） |
| 本机 maker v1 毛利 | 24h 数据（T6） | **−0.63bp/fill**（与 HYV −0.5bp 同量级） |
| 本机强穿比例（真时延 feed） | T6 复查 | 52.9% 名义按 taker 计费 |
| Binance 现货 maker 费（BNB 抵扣后） | 项目既有事实 | 7.5bp/边 → 结构性不可行 |

## 它不解决什么（诚实边界）

- **趋势信号不改变填单级逆选择**：趋势 α 作用于分钟~小时级敞口方向，而做市盈亏发生在每一笔填单的 markout 上——两个时间尺度的问题，前者救不了后者[4][3]。
- **「稳定」无从谈起单市场单日**：外部证据也基于多市场 157 天；我们的单日数据统计功效不足（既有结论）。
- **信号偏移的泄漏风险是内生对抗**：对手（知情交易者/其它 MM）会读取你的报价偏移反向利用[2]——这解释了为何实证中即使有 α 的做市商也难以把 fill 拉正。
- **点差尺度天花板**：BTC 1-tick 点差 0.21bp，即使完美吃满点差也远低于费后目标——盈利必然依赖多市场叠加与对手盘识别，而非点差本身。
- 本调研未实施任何代码/交易；本机 maker v1 是粗实现（单边 touch-join），真做市 v2（双边+库存+填单门控）尚未构建。

## 可选下一步（唯一推荐）

**AWS 阶段的「做市 v2」最小验证**：双边报价 + 趋势目标仓位（库存偏移形式，不滑报价）+ OBI 填单门控（只接最优桶方向的单）+ post-only 护栏，跑在 0/返佣费率的市场（Hyperliquid 型或 BitMEX 型返佣）——这是外部证据与本地证据共同指向的唯一有正期望假设的组合。前提仍是先确认费率结构。

## Sources

[1] https://arxiv.org/html/1206.4810v1 — Fodra & Barros: HF market-making with inventory constraints and directional bets
    > "we add an inventory-risk-aversion parameter that penal"
    > "o extreme events, either via fat tails or directional bets, improves the average PNL"
[2] https://aiquantforge.com/articles/market-making-and-informed-trading-leakage-of-information-and-adverse-selection — Cartea et al. 泄漏论文分析：完美漂移信号对 dealer 可能为零
    > "A dealer with a perfect drift forecast can do better by keeping it out of"
    > "Signal skew gives away the forecast. Inventory skew can slow the informed trader without giving him the signal."
[3] https://www.delta-tech-systems.com/research/markout-vs-rebate — Delta Tech: markout vs rebate 实测（CEX perp）
    > "mean per-fill markout landed in the −1 to −2 bp band against a maker rebate around +0.5 bp"
[4] https://hyvprotocol.com/blog/hyperliquid-market-making-order-book-imbalance.html — HYV: Hyperliquid 1.48 亿 maker fill 实测
    > "The average fill earned +0.17 bps one second after it filled and −0.5 bps after 60 seconds. At the 1.5 bps base maker fee, that is −2.0 bps a fill."
    > "Best order-book imbalance bucket about 0.5 bps better than the worst at 60 s"
    > "Fills against liquidations +2.0 bps at 1 s before fees"
[5] https://quantmemo.com/concepts/market-making-with-alpha — QuantMemo: signal skew + inventory skier 公式结构
    > "bid = mid - spread/2 + skew_inv + skew_sig, offer = mid + spread/2 + skew_inv +"
[6] https://tr8dr.github.io/CryptoMM — Tr8dr: 加密做市实务与返佣经济学
    > "BitMEX is an exception, providing a 2.5bps rebate for maker trades, though charges 5bps for aggressive exits"
    > "would lead to a 2 bps+ / position profit on average , assuming passive entry and exit"
    > "Conditioning on various signals I have been able to increase the profitable liquidation % to up to 97%"
[7] https://www.worldscientific.com/doi/full/10.1142/S0219024920500168 — Cartea & Wang: Market Making with Alpha Signals
[8] https://github.com/nautechsystems/nautilus_trader/blob/74d57e7e/crates/trading/src/examples/strategies/composite_market_maker/README.md — nautilus_trader composite_market_maker：库存偏移+信号偏移参考实现
