# HFT Signals 容器化部署指南

本文档介绍如何使用 Docker 容器化部署高频交易信号生成系统。

## 🏗️ 系统架构

```
┌─────────────────┐    ┌─────────────────┐    ┌─────────────────┐
│   HFT Signals   │    │    InfluxDB     │    │      Redis      │
│   (Rust App)    │───▶│  (时序数据库)    │    │   (消息队列)     │
│                 │    │                 │    │                 │
└─────────────────┘    └─────────────────┘    └─────────────────┘
         │                                              ▲
         │                                              │
         └──────────────────────────────────────────────┘
                        发布因子信号
```

## 🚀 快速开始

### 1. 环境准备

确保已安装以下软件：
- Docker (>= 20.0)
- Docker Compose (>= 2.0)

### 2. 配置环境变量

```bash
# 复制环境配置文件
cp .env.example .env

# 编辑配置文件
vim .env
```

### 3. 启动系统

```bash
# 使用启动脚本（推荐）
./scripts/start.sh

# 或手动启动
docker-compose up -d
```

### 4. 查看日志

```bash
# 使用日志脚本
./scripts/logs.sh

# 或直接查看
docker-compose logs -f hft_signals
```

## 📊 服务说明

### HFT Signals 应用
- **端口**: 无对外端口
- **功能**: 
  - 连接 Binance WebSocket 获取实时交易数据
  - 计算高频因子（OFI、VPIN、价格冲击等）
  - 存储数据到 InfluxDB
  - 发布信号到 Redis

### InfluxDB
- **端口**: 8086
- **Web UI**: http://localhost:8086
- **默认账户**: admin / hft_admin_password
- **数据库**: hft-bucket

### Redis
- **端口**: 6379
- **密码**: hft_redis_password
- **频道**:
  - `hft:factors:btcusdt` - BTC 因子数据
  - `hft:factors:all` - 所有因子数据
  - `hft:signals:btcusdt` - BTC 交易信号

## 📡 Redis 订阅者

启动订阅者来接收实时信号：

```bash
# 启动订阅者
docker-compose --profile subscriber up -d redis_subscriber

# 查看订阅者日志
docker-compose logs -f redis_subscriber
```

## 🔧 配置说明

### 环境变量

| 变量名 | 说明 | 默认值 |
|--------|------|--------|
| `BINANCE_SYMBOL` | 交易对 | BTCUSDT |
| `OUTPUT_INTERVAL` | 输出间隔(秒) | 1 |
| `INFLUXDB_URL` | InfluxDB 地址 | http://influxdb:8086 |
| `INFLUXDB_ORG` | InfluxDB 组织 | hft-org |
| `INFLUXDB_BUCKET` | InfluxDB 桶 | hft-bucket |
| `INFLUXDB_TOKEN` | InfluxDB 令牌 | hft-super-secret-auth-token |
| `REDIS_URL` | Redis 连接字符串 | redis://hft_redis_password@redis:6379 |

### 数据存储

- **InfluxDB 数据**: `influxdb_data` 卷
- **Redis 数据**: `redis_data` 卷
- **InfluxDB 配置**: `influxdb_config` 卷

## 📈 数据格式

### InfluxDB 数据结构

#### factors 表
```
measurement: factors
tags:
  - symbol: 交易对 (如 BTCUSDT)
  - deployment: 部署方式 (docker)
fields:
  - corrected_ofi: 修正版OFI
  - vpin: VPIN毒性
  - price_impact: 价格冲击
  - liquidity: 流动性
  - order_book_slope: 订单簿斜率
  - microstructure_noise: 微观结构噪音
timestamp: 纳秒时间戳
```

#### market_price 表
```
measurement: market_price
tags:
  - symbol: 交易对
  - deployment: 部署方式
fields:
  - price: 价格
timestamp: 纳秒时间戳
```

### Redis 消息格式

```json
{
  "symbol": "BTCUSDT",
  "timestamp": "2025-01-07T14:30:00.123Z",
  "factors": {
    "corrected_ofi": 0.123456,
    "vpin": 0.654321,
    "price_impact": 0.001234,
    "liquidity": 1.234567,
    "order_book_slope": 0.000123,
    "microstructure_noise": 0.234567
  },
  "market_data": {
    "price": 45000.12,
    "quantity": 0.001234,
    "trade_count": 12345,
    "trade_frequency": 123.45
  },
  "risk_assessment": {
    "overall_rating": "🟡 中等风险 - 适度交易",
    "risk_factors": ["订单流严重不平衡"],
    "positive_factors": ["微观结构噪音较低"],
    "risk_score": 1,
    "positive_score": 1
  }
}
```

## 🛠️ 运维命令

### 查看服务状态
```bash
docker-compose ps
```

### 重启服务
```bash
docker-compose restart hft_signals
```

### 更新应用
```bash
# 重新构建镜像
docker-compose build hft_signals

# 重启应用
docker-compose up -d hft_signals
```

### 备份数据
```bash
# 备份 InfluxDB 数据
docker-compose exec influxdb influx backup /tmp/backup
docker cp $(docker-compose ps -q influxdb):/tmp/backup ./backup

# 备份 Redis 数据
docker-compose exec redis redis-cli BGSAVE
```

### 清理系统
```bash
# 停止并清理
./scripts/stop.sh

# 或手动清理
docker-compose down -v --rmi all
```

## 🔍 故障排查

### 常见问题

1. **端口冲突**
   ```bash
   # 检查端口占用
   lsof -i :8086
   lsof -i :6379
   ```

2. **内存不足**
   ```bash
   # 检查容器资源使用
   docker stats
   ```

3. **网络连接问题**
   ```bash
   # 检查容器网络
   docker network ls
   docker-compose exec hft_signals ping influxdb
   ```

### 日志分析

```bash
# 查看应用日志
docker-compose logs hft_signals | grep ERROR

# 查看 InfluxDB 日志
docker-compose logs influxdb | tail -100

# 查看 Redis 日志
docker-compose logs redis | tail -100
```

## 📊 监控和告警

### InfluxDB 查询示例

```sql
-- 查看最近1小时的因子数据
SELECT * FROM factors 
WHERE time >= now() - 1h

-- 查看价格冲击统计
SELECT mean(price_impact) * 10000 as avg_impact_bps
FROM factors 
WHERE time >= now() - 1h
GROUP BY time(1m)
```

### Redis 监控

```bash
# 连接 Redis 查看状态
docker-compose exec redis redis-cli -a hft_redis_password info

# 监控发布订阅
docker-compose exec redis redis-cli -a hft_redis_password monitor
```

## 🚀 生产部署建议

1. **安全配置**
   - 修改默认密码
   - 使用 TLS 加密
   - 配置防火墙规则

2. **性能优化**
   - 调整容器资源限制
   - 优化 InfluxDB 配置
   - 使用 Redis 集群

3. **高可用**
   - 使用 Docker Swarm 或 Kubernetes
   - 配置数据备份策略
   - 设置健康检查和自动重启

4. **监控告警**
   - 集成 Prometheus + Grafana
   - 配置日志聚合
   - 设置关键指标告警