# SPEC: maker v2（USDC 永续）× AWS 两线推进

**状态**：待用户确认 · **来源**：grill 两轮（2026-12-16）· **决议锚**：ADR-0001

## Problem

本地研究已闭环（T1~T10）：信号预测力真实（1s AUC 0.87）但毛利密度 0.34bp/边，在旧费率结构下无盈利路径。新解锁条件：Binance USDC 永续 **maker 0 / taker 4bps** 满足盈利必要条件。需要在该市场验证「三层毒流防御的 maker v2」能否达到 kill 线之上的净期望。

## Solution

两线并行：
- **本地线（阶段 A，立即）**：公开数据研究 + 全部代码开发与本地验证（含 mock 测试），推送到 git 远端
- **AWS 线（阶段 B，用户执行 pull + 长录）**：东京实例实录 7 天 tick 级 L2（Binance fstream + OKX WS）→ 回测评估 kill criteria

## 用户故事

1. 作为策略负责人，我要在 USDC 永续真实数据上看到 maker v2 的费后净期望，以便决定继续或终止（kill 线 +0.5bp/fill）
2. 作为工程执行者（用户），我要一条 `git pull && 一键脚本` 就能启动双所录制，不需要理解代码内部
3. 作为研究节点（本机），我要在 AWS 录制期间继续产出信号研究（VPIN/毒流），不阻塞等待
4. 作为所有参与者，我们要唯一事实源：git 仓库 + 飞书文档，进度不靠口头

## 实现决策（无代码细节）

1. **市场/费率**：Binance USDC 永续 BTCUSDC/ETHUSDC，maker 0/taker 4bps；USDT 对仅作参照；OKX 仅录行情
2. **数据**：
   - 本地可下：`data.binance.vision` futures aggTrades（tick 成交流）+ bookDepth（1s）——阶段 A 原料
   - tick 级 L2：AWS 实录（fstream + OKX 公共 WS），7 天起步，小时轮转 JSONL 复用现有 schema
3. **模块**：
   - VPIN 因子（体钟桶化，aggTrades 驱动）入 factors + 交叉校验
   - markout 标注器（fill→1s/60s）
   - 毒流门控分数 T（VPIN + obi/hawkes/net_passive_z 复合）
   - maker v2 状态机（双边/单侧/拉宽/全撤 + post-only 护栏 + 库存偏移）在 hft-runner
   - data_recorder 扩展 fstream/OKX 端点（本地 mock 测试，AWS 真连接）
4. **回测口径**：0.001 BTC/单、仓位上限 0.01、订单时延 10ms 常量模型、ProbQueueModel；USDC perp tick/lot 从 aggTrades 价格增量分布推断 + AWS 实测校准
5. **工程流**：本地开发+测试 → push → 用户 AWS pull 执行（本机无 AWS 访问权）

## 测试决策

- 每个新因子：手算 golden 单测 + Python 全序列交叉校验（既有纪律）
- 状态机：构造确定性簿序列（已知毒流/无毒流剧本）验证模式切换
- 录制器：mock WS server 测重连/退避/schema（fapi 本地阻断，真连接只在 AWS）
- 回测：先在既有 24h 现货数据冒烟（费率参数不同、逻辑等价），再上 USDC perp L2
- **验收 = kill criteria**：7 天回测 maker 填单净期望（含 taker 出场费）≥ +0.5bp/fill 且斜率为正 → 继续；否则终止该方向并归档

## Out of scope

- 实时下单引擎、真实账户 API、风控熔断（回测通过后另立 spec）
- OKX 作为执行市场（阶段 2+ 评估）
- DeepLOB、fapi 合约信号族研究（信息源已够用，先验证主线）
- 多策略组合/资金管理

## Open questions

1. **git 远端**：沿用现有 GitHub 远端（公开仓库，AWS 可匿名 pull，已验证可用）？还是你有 Gitea 实例要我加第二 push 目标（需给我 URL）——推荐：沿用 GitHub，如需 Gitea 给地址我加 remote
2. USDC perp 实际 tick/lot 值（阶段 B 实测校准，不阻塞开发）

## Tickets（含阻塞边）

| # | 票 | 线 | 依赖 | 验证物 |
|---|---|---|---|---|
| A1 | aggTrades 下载器（USDC perp 多日→jsonl） | 本地 | — | 下载脚本 + 数据入仓（gitignore）|
| A2 | VPIN 因子模块 | 本地 | A1 | golden 单测 + 交叉校验通过 |
| A3 | markout 标注器 + 毒流条件研究 | 本地 | A1 | 研究报告（云文档）|
| A4 | data_recorder 扩展（fstream+OKX，mock 测试）| 本地 | — | mock 测试全绿 + runbook 草案 |
| A5 | maker v2 状态机（hft-runner）+ 现货冒烟 | 本地 | A2（门控信号） | 现货 24h 冒烟报告 |
| B1 | AWS 环境 runbook（工具链+构建+测试）| 文档 | — | 用户在 AWS 上跑通自检 |
| B2 | 双所 7 天实录启动 | AWS | A4, B1 | 录制存活监控 + 数据落盘 |
| B3 | maker v2 USDC perp 回测 | AWS | B2, A5 | 回测报告（费后净期望） |
| B4 | kill criteria 评估与裁决 | AWS/本地 | B3 | 裁决文档（云文档 + spec 追加） |

并行度：A1-A4 全并行；A5 在 A2 后；B 线用户侧按 runbook 走。

---

## Grill 第二轮决议（2026-12-18，全按推荐）

1. **Q1/Q2**：B2 尚未启动 → 录制器已加 fapi 流（markPrice@1s + 60s OI 轮询），东京启动前完成，避免补录
2. **Q3**：C1（成交游程失衡）+ C2（簿慢 EMA 反号变体）+ C3（多重检验校正）批准；C4（Kyle λ 等）**砍**，等 C1-C3 与 B 线出结果再议
3. **Q4**：B4 裁决窗口 = **7 天初判 + 条件性 14 天终判**（7 天数据若距 kill 线 ±0.2bp 外直接裁决；灰区续录 7 天终判）
4. **Q5**：本地优先级 = B3 准备 > C 票（关键路径原则）
5. **B3 准备完成项**：jsonl_to_npz 已天然兼容 futures 载荷（fstream 的 E/U/u/b/a/pu 与 spot 同构；markPrice/OI 行自动跳过）；calibrate_tick_lot.py 实测 BTCUSDC perp = tick 0.1 / lot 0.001；hft-runner tick/lot 已参数化（第 15/16 参数）

执行状态：C1/C2 因子已实现并入库（207/207 测试）；C3 多重检验校正脚本待下一批。

## B2 修订（2026-12-18，AWS 实测反馈）

- 修正 aws_record_7d.sh 分钟换算 bug（168 被当分钟 → 2.8h 即退；现 MINUTES=DAYS*60）
- 磁盘约束（56GB 余量 / 3 进程 16GB/天）：改为 **3 天、仅 BTCUSDC 永续**（~10GB/天）
- systemd-run 启动（rhs-recorder 单元，脱离 hermes-gateway cgroup）
- 每小时 zstd 压缩保底（hourly_compress.sh + cron，跳过 70 分钟内活跃文件）
- B4 裁决窗口随样本缩短调整：3 天初判（≥0.7 继续），≤0.3 与灰区均续录至 7 天复验，14 天仅 7 天仍灰区时启用
