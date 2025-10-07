# 更新日志

本文档记录了 RustHFTSignals 项目的所有重要变更。

格式基于 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.0.0/)，
并且本项目遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

## [未发布]

### 新增
- 完善 .gitignore 文件，添加更全面的忽略规则

## [0.1.0] - 2025-01-07

### 新增
- 初始化高频交易信号生成系统
- 实现综合高频因子计算系统：
  - 修正版订单流不平衡 (Corrected OFI)
  - 成交量同步概率 (VPIN)
  - 价格冲击计算
  - 流动性度量 (Amihud 非流动性)
  - 订单簿斜率分析
  - 微观结构噪音估计
- 集成 Binance WebSocket 实时数据流
- 添加 InfluxDB 数据存储支持
- 实现实时市场风险评估和交易建议
- 支持多种因子计算方法和统计分析
- 添加完整的错误处理和重连机制
- 每秒输出综合分析报告和数据存储

### 技术特性
- 使用 Rust 语言实现，保证内存安全和高性能
- 异步编程模型，支持高并发数据处理
- 模块化设计，易于扩展和维护
- 完整的单元测试和基准测试
- 支持 Docker 容器化部署

### 依赖
- tokio: 异步运行时
- serde: 序列化/反序列化
- chrono: 时间处理
- influxdb2: 时序数据库客户端
- tokio-tungstenite: WebSocket 客户端
- log/env_logger: 日志记录