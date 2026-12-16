# ADR-001: 目标市场定为 Binance USDC 永续合约

## Context

本地阶段（T1~T10）结论：信号预测力真实但毛利密度 0.34bp/边，在 7.5bps 双边费率下任何 taker/maker 路径均无正期望；判定盈利必要条件之一为 maker 费率 ≤ ~0.4bp/边。用户确认其 Binance USDC 本位永续合约费率为 **maker 0 / taker 4bps**——满足必要条件。

## Decision

1. 主战场切换为 **Binance USDC 永续**（首选 BTCUSDC、ETHUSDC），USDT 对保留为流动性与 lead-lag 参照。
2. 策略主线 = maker v2（三层毒流防御：VPIN 门控 + 库存偏移 + post-only 护栏），长周期（2~10s）择时信号仅作库存偏移输入，不单独成线。
3. OKX 为 lead-lag 参照市场（阶段 1 不下单）。
4. **Kill criteria**：7 天多市场回测中 maker v2 费后净期望 < +0.5bp/fill 且无改进斜率 → 终止该方向。
5. 数据：本地用公开 aggTrades（tick 成交流）+ bookDepth（1s）先行流研究；tick 级 L2 由 AWS 东京实录（Binance fstream + OKX WS，7 天起步）。

## Consequences

- 工具链需扩展：data_recorder 加 fstream/OKX 端点；hft-runner 费用模型参数换为 maker 0/taker 4bps；USDC perp 的 tick/lot 需实测校准。
- USDC 对流动性仅 USDT 对 ~22%：簿更薄 → 点差捕获更大但队列/逆选择动态更差，回测结论不可从 USDT 对外推。
- Binance 现货路线（含此前全部现货回测结论）归档为「费率不可行」案例，不再投入。
- fapi/fstream 本地网络阻断不变——该路线的全部实盘数据工作在 AWS 上进行。
