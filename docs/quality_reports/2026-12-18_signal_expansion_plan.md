# 信号库拓展规划：Aperiodic 永续微观结构论文精炼 × RustHFTSignals

**日期**：2026-12-18 · **论文**：Szemerey & Szulyovszky《Microstructure Signals and Crypto Perpetual Futures Returns from Five Minutes to Twenty Days》（Aperiodic, 2026-12）[1] · **对照基线**：本仓 17 信号面板 + T8/T3 验收报告

---

## 一、论文在做什么（一段话）

195 个微观结构指标（18 数据集：成交带、BBO、25 档簿快照、标记价/指数价、资金费率、持仓量），Binance USDT 永续，z 分数对合约自身 60 日历史标准化，检验 5 分钟~20 天 horizon 的自身收益预测力；用 Driscoll-Kraay 标准误 + Romano-Wolf bootstrap 多重检验校正（975 个 5 分钟检验中 178 个幸存）[1]。

## 二、与本项目独立结论的互证（先说这个，因为它校准了置信度）

| 论文发现 | 本项目独立结论（完全独立方法） | 互证强度 |
|---|---|---|
| 最强预测子 = 顶档簿失衡（t=21.4）[1] | T8：26 特征 CatBoost ≈ microprice 单特征（全 horizon ±0.004） | **强** |
| +1σ 顶档失衡 → 0.77bp/5min，**小于点差往返 0.92bp（费前）**[1] | T7：1s 移动天花板 0.25bp/回合 vs taker 费 15bp/回合 = 结构性封死 | **强**（同一堵墙） |
| 净 taker 买入 t=−7.5（**反转**，价格压力回吐）[1] | A3：逆流挂单 markout 优于顺流（4/6 数据集） | **强** |
| 信息「在一根 bar 内进入价格」 | T3：信号 +30s 延迟毛利全灭 | 中 |
| 日线无任何指标预测波动率缩放收益（BTC 净额后除外）[1] | T5：状态转移不可预测（快特征不含慢状态信息） | 中 |

**判定**：两个完全独立的研究管线在「预测力真实但集中于顶档失衡、幅度被点差/费用结构性封顶、方向带反转性质」上互相印证——我们对单源集中的结论置信度可以上调。

## 三、论文中的新信号（对照我们 17 信号后的增量清单）

### 第一梯队（论文幸存者 + 我们完全没有 + 数据可得）

| 新信号 | 论文证据 | 本仓状态 | 实现路径 |
|---|---|---|---|
| **成交游程失衡（最长同向连续成交 run，按量归一）** | 日线 BTC 净额后幸存（t=−4.0~−4.4 带控制变量）[1]；5 分钟层 t=−4.0 且**比簿信号持久一个 bar** | 无（trade_sign_acf 是符号自相关，非游程长度） | aggTrades 逐笔可算，**本地立即能做**（data_usdc 已有 417 万笔） |
| **持仓量 OI（及其变化）** | 日线 BTC 净额后幸存，净资金费后仍成立[1] | 完全无（fapi 族） | **AWS 解锁**（fapi/fstream 公共流），对应 spec 既有「未见信息源」方向 |
| **资金费率 + 基差（mark−index）/ mark−last 缺口** | 衍生品列组，与基差类相关聚类[1] | 完全无（fapi 族） | AWS（fstream 有 markPrice 流） |
| **簿的时间平均 vs 瞬时值的分离** | 「小时簿均值以**反号**预测且滞后一小时仍存活」（瞬时簿信号一 bar 内耗尽）[1] | 无（我们全部信号是瞬时值） | 网格信号加 EMA/窗口均值变体——**本地可做**，正交性预期高 |

### 第二梯队（论文有证据、我们有近亲需辨析）

| 新信号 | 论文证据 | 本仓近亲 | 差异 |
|---|---|---|---|
| Kyle λ 代理（成交收益×带符号量的协方差/方差） | t=+0.65 组内最强价格冲击类[1] | 旧库 price_impact | 口径不同（回归 λ vs 冲击比率），值得并立 |
| 大单反转（top-10% 成交后 5 笔收益均值） | −0.11 方向[1] | A3 大单门控（回避而非信号） | 论文把它当**信号**（反转），我们只当门控——可升级为双向使用 |
| 方向性冲击不对称（买卖冲击差） | 论文价格冲击组[1] | 无 | 新增 |
| Amihud 类非流动性（\|收益\|/名义额） | −0.20[1] | 旧库近亲 | 低优先 |
| tick 方向游程（逐笔方向连续性） | 订单流组[1] | trade_sign_acf 近亲 | 低优先 |

### 明确不做

- **VPIN**：论文注明厂商自己的「流毒性分数列在所有日线文件中为空」[1]——外部佐证了我们在 A3 的发现（VPIN 分位分离符号不稳，降级为宽度信号）。
- 日线级组合信号：论文样本外未对冲即失效、BTC 对冲后 Sharpe 1.00（t=2.13）[1]——依赖跨合约组合与对冲基建，超出当前单标的范围，仅记录。

## 四、方法论增量（论文送的三件工具）

1. **多重检验校正纪律**：我们 17 信号 × 6 horizon × 双币 = 204 个检验从未做 Romano-Wolf/bootstrap 校正——论文证明未校正的 t 值会膨胀约 3 倍。**行动**：harness 加 bootstrap step-down 家族校正（纯计算，本地可做，优先级高）
2. **对自身历史的 z 分数（60 日）**：与我们滚动 z 同构，但论文的窗口/口径值得对齐复验
3. **BTC 净额评估**：多标的阶段必须带上（否则共同运动造成的假显著）

## 五、拓展规划（并入 SPEC_MAKER_V2 票序）

| 票 | 内容 | 线 | 依赖 | 优先级 |
|---|---|---|---|---|
| **C1** | 成交游程失衡因子（aggTrades 逐笔 run 长度，量归一）+ golden 测试 + 交叉校验 | 本地 | 无（data_usdc 在手） | **高**（论文第一幸存族） |
| **C2** | 簿信号时间平均变体（小时级 EMA 反号信号，与瞬时版并列对照） | 本地 | 无 | **高**（论文独特发现） |
| **C3** | harness 多重检验校正（Romano-Wolf bootstrap，对既有 17×6 结果补课） | 本地 | 无 | **高**（结论可信度基础设施） |
| C4 | Kyle λ 代理 + 大单反转信号化 + 冲击不对称 | 本地 | 无 | 中 |
| C5 | OI/资金费率/基差信号（fapi 族） | AWS | B2 录制（加 fstream markPrice/OI 流） | 高但阻塞于 AWS |
| C6 | 新信号并入 ML 面板 → 门控/宽度端消费 | 本地 | C1-C4 | 中 |

执行顺序：C1~C3 与 AWS 等待期并行（本地零依赖），C5 随 B2 录制扩展一并启动。

## 六、它不解决什么（边界）

- 论文 horizon 是 **5 分钟起步**，我们的决策网格是 250ms~10s——论文结论对「分钟级以上」直接适用，对我们最短 horizon 只提供方向性外推（顶档失衡在 250ms~10s 已由本仓自己验证）
- 论文是 USDT 永续（100 流动性合约横截面），我们主战场是 USDC 永续单标的——游程/OI 族结论需在 USDC 对上复验
- 作者为数据商（Aperiodic）联合创始人，数据需订阅——**我们不用其数据，只用其信号清单与结论做对照**（全部信号从交易所原生数据自算）
- Sharpe 1.00 的组合依赖 BTC 对冲与 5bp/换手成本假设——不是我们的执行形态，不可直接引用为盈利证据

## Sources

[1] https://aperiodic.io/research/papers/microstructure-signals-crypto-perpetual-futures-2026.pdf — Szemerey & Szulyovszky: Microstructure Signals and Crypto Perpetual Futures Returns (Aperiodic, 2026-12)
    > "A top-of-book imbalance one standard deviation above its recent mean predicts a return of 0.77 basis points over the next five minutes, less than a round trip across the median quoted spread of the same contracts (0.92 basis points) before exchange fees"
    > "net taker buying over the bar has a t-statistic of"
    > "the BTC-hedged composite keeps a Sharpe ratio of 1.00 in the second half (t = 2.13)"
    > "averages of the book over the hour predict with the opposite sign and, unlike the book at the end of a five-minute bar, keep predicting when the return starts an hour later"
    > "We test 195 measures of order flow, liquidity, and positioning as predictors of crypto perpetual futures returns on Binance from five minutes to twenty days"
    > "t-statistic of −7.5, so a bar of unusually heavy buying is followed by a slightly lower return"
    > "They come from the longest runs of same-
side trades in the day, relative to the day"
