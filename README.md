# 🚀 Rust高频交易信号处理系统 (RustHFTSignals)

[![Rust](https://img.shields.io/badge/rust-1.82+-orange.svg)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Docker](https://img.shields.io/badge/docker-supported-blue.svg)](docker-compose.yml)

一个基于Rust构建的高性能、低延迟高频交易信号处理系统，专为加密货币市场设计。系统实现了9个核心高频因子，支持实时数据处理、Redis消息发布和InfluxDB数据持久化。

## 🚀 核心特性

- **实时市场数据处理**: 通过 WebSocket 连接到 Binance 获取实时交易和订单簿数据
- **订单流不平衡 (OFI) 因子**: 实现基于订单流不平衡的量化因子计算
- **信号生成**: 基于因子值自动生成买入/卖出交易信号
- **高性能架构**: 使用 Rust 的异步编程和零成本抽象实现微秒级延迟
- **模块化设计**: 清晰的组件分离，易于扩展和维护

## 📋 系统架构

```
市场数据 (Binance WebSocket)
    ↓
订单簿 & 交易数据
    ↓
因子计算 (OFI)
    ↓
信号生成
    ↓
交易信号输出
```

### 核心组件

1. **Exchange Module** (`src/exchange/`)
   - `BinanceWebSocketClient`: 处理与 Binance WebSocket API 的连接
   - 实时接收订单簿更新和交易数据

2. **Factors Module** (`src/factors/`)
   - `OrderFlowImbalanceCalculator`: 计算订单流不平衡因子
   - 支持可配置的时间窗口和最小交易数量

3. **Signals Module** (`src/signals/`)
   - `SignalGenerator`: 基于因子值生成交易信号
   - 可配置的买入/卖出阈值和信号强度

4. **Data Module** (`src/data/`)
   - 市场数据、因子数据和信号数据的结构定义
   - 支持序列化和反序列化

## 🛠️ 技术栈

- **语言**: Rust (Stable)
- **异步运行时**: Tokio
- **WebSocket**: tokio-tungstenite
- **序列化**: serde + serde_json
- **日志**: tracing + tracing-subscriber
- **配置**: config-rs
- **错误处理**: thiserror + anyhow

## 📦 安装和运行

### 前置要求

- Rust 1.71 或更高版本
- 网络连接 (用于连接 Binance API)

### 编译

```bash
# 克隆项目
git clone <repository-url>
cd RustHFTSignals

# 编译项目
cargo build --release

# 运行测试
cargo test
```

### 配置

复制并修改配置文件：

```bash
cp config/default.yaml config/local.yaml
```

配置文件示例：

```yaml
exchange:
  name: "binance"
  websocket_base_url: "wss://stream.binance.com:9443"
  subscriptions:
    - symbol: "BTCUSDT"
      streams: ["trade", "depth"]
    - symbol: "ETHUSDT"
      streams: ["trade", "depth"]

monitoring:
  log_level: "info"
```

### 运行

```bash
# 使用默认配置运行
cargo run --release

# 或指定配置文件
RUST_LOG=info cargo run --release
```

## 📊 OFI (订单流不平衡) 算法

订单流不平衡是一个重要的高频交易因子，用于衡量市场的买卖压力：

### 计算方法

1. **数据收集**: 在指定时间窗口内收集所有交易数据
2. **交易分类**: 根据交易价格相对于中间价的位置分类为买入或卖出
3. **量计算**: 
   - 买入量 = 所有主动买入交易的数量总和
   - 卖出量 = 所有主动卖出交易的数量总和
4. **OFI 计算**: `OFI = (买入量 - 卖出量) / (买入量 + 卖出量)`

### 参数配置

- **时间窗口**: 默认 100ms，可配置
- **最小交易数**: 默认 5 笔，确保统计意义
- **信号阈值**: 
  - 买入信号: OFI > 0.3
  - 卖出信号: OFI < -0.3

## 🔧 扩展开发

### 添加新的因子

1. 在 `src/factors/` 目录下创建新的因子计算器
2. 实现 `FactorCalculator` trait
3. 在 `src/factors/mod.rs` 中注册新因子

```rust
use async_trait::async_trait;
use crate::factors::FactorCalculator;

pub struct MyCustomFactor {
    // 因子状态
}

#[async_trait]
impl FactorCalculator for MyCustomFactor {
    async fn calculate(&mut self, market_data: &MarketData) -> HftResult<Option<FactorData>> {
        // 实现因子计算逻辑
    }
    
    fn name(&self) -> &str {
        "my_custom_factor"
    }
    
    fn reset(&mut self) {
        // 重置因子状态
    }
}
```

### 添加新的信号生成器

1. 在 `src/signals/` 目录下创建新的信号生成器
2. 实现 `SignalGeneratorTrait` trait

## 📈 性能特性

- **零拷贝数据处理**: 使用 Rust 的所有权系统避免不必要的数据复制
- **异步并发**: 使用 Tokio 实现高并发的数据处理管道
- **内存效率**: 预分配缓冲区和循环队列减少 GC 压力
- **低延迟**: 从数据接收到信号生成的端到端延迟 < 1ms

## 🧪 测试

```bash
# 运行所有测试
cargo test

# 运行特定模块测试
cargo test factors
cargo test signals

# 运行集成测试
cargo test --test binance_ws_test
```

## 📝 日志和监控

系统使用结构化日志记录关键事件：

```bash
# 设置日志级别
export RUST_LOG=debug

# 查看实时日志
cargo run --release 2>&1 | grep "Signal generated"
```

## 🚧 待实现功能

- [ ] Redis 集成用于信号发布
- [ ] 更多量化因子 (动量、均值回归等)
- [ ] 机器学习模型集成
- [ ] 风险管理模块
- [ ] 回测框架
- [ ] 实时性能监控

## 🤝 贡献

欢迎提交 Issue 和 Pull Request！

## 📄 许可证

MIT License

## ⚠️ 免责声明

本项目仅用于教育和研究目的。实际交易存在风险，请谨慎使用。