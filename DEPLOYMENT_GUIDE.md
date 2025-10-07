# RustHFTSignals 容器化部署指南

本文档详细记录了 RustHFTSignals 高频交易信号生成系统的容器化部署方案，包括完整的安装步骤、配置说明和运维指南。

## 📋 目录

- [系统概述](#系统概述)
- [环境要求](#环境要求)
- [项目结构](#项目结构)
- [快速部署](#快速部署)
- [详细配置](#详细配置)
- [服务管理](#服务管理)
- [数据管理](#数据管理)
- [监控运维](#监控运维)
- [故障排查](#故障排查)
- [生产部署](#生产部署)

## 🎯 系统概述

### 架构图

```
┌─────────────────────────────────────────────────────────────────┐
│                    RustHFTSignals 容器化架构                      │
├─────────────────────────────────────────────────────────────────┤
│                                                                 │
│  ┌─────────────┐    ┌─────────────┐    ┌─────────────┐         │
│  │   Binance   │    │ HFT Signals │    │  InfluxDB   │         │
│  │  WebSocket  │───▶│   (Rust)    │───▶│ (时序数据库) │         │
│  │             │    │             │    │             │         │
│  └─────────────┘    └─────────────┘    └─────────────┘         │
│                             │                                   │
│                             ▼                                   │
│                    ┌─────────────┐    ┌─────────────┐         │
│                    │    Redis    │    │ Subscriber  │         │
│                    │ (消息队列)   │───▶│  (订阅者)   │         │
│                    │             │    │             │         │
│                    └─────────────┘    └─────────────┘         │
│                                                                 │
└─────────────────────────────────────────────────────────────────┘
```

### 核心功能

1. **实时数据处理**: 连接 Binance WebSocket，处理实时交易数据
2. **高频因子计算**: 计算 6 种高频因子（OFI、VPIN、价格冲击等）
3. **数据持久化**: 使用 InfluxDB 存储时序数据
4. **实时消息**: 通过 Redis 发布订阅实时信号
5. **容器化部署**: 完整的 Docker 容器编排方案

## 🔧 环境要求

### 硬件要求

| 组件 | 最低配置 | 推荐配置 |
|------|----------|----------|
| CPU | 2 核心 | 4 核心+ |
| 内存 | 4GB | 8GB+ |
| 存储 | 20GB | 100GB+ SSD |
| 网络 | 10Mbps | 100Mbps+ |

### 软件要求

| 软件 | 版本要求 | 说明 |
|------|----------|------|
| Docker | >= 20.0 | 容器运行时 |
| Docker Compose | >= 2.0 | 容器编排 |
| Git | >= 2.0 | 代码管理 |
| 操作系统 | Linux/macOS/Windows | 支持 Docker |

### 网络要求

- 能够访问 Binance API (wss://stream.binance.com:9443)
- 开放端口：8086 (InfluxDB)、6379 (Redis)
- 内网通信：容器间网络互通

## 📁 项目结构

```
RustHFTSignals/
├── 容器化配置
│   ├── Dockerfile                              # 主应用容器配置
│   ├── Dockerfile.subscriber                   # 订阅者容器配置
│   ├── docker-compose.yml                     # 服务编排配置
│   └── .env.example                           # 环境变量模板
├── 应用程序
│   ├── examples/
│   │   ├── comprehensive_factors_demo_containerized.rs  # 容器化主应用
│   │   └── redis_subscriber_demo.rs           # Redis 订阅者示例
│   └── src/                                   # 核心库代码
├── 运维脚本
│   ├── scripts/
│   │   ├── start.sh                           # 启动脚本
│   │   ├── stop.sh                            # 停止脚本
│   │   └── logs.sh                            # 日志查看脚本
├── 文档
│   ├── README_DOCKER.md                       # Docker 部署文档
│   ├── DEPLOYMENT_GUIDE.md                    # 本部署指南
│   └── CHANGELOG.md                           # 版本变更记录
└── 配置文件
    ├── Cargo.toml                             # Rust 项目配置
    └── config/                                # 应用配置目录
```

## 🚀 快速部署

### 1. 获取代码

```bash
# 克隆项目
git clone <repository-url> RustHFTSignals
cd RustHFTSignals

# 切换到最新版本
git checkout develop
```

### 2. 环境配置

```bash
# 复制环境配置文件
cp .env.example .env

# 编辑配置文件（根据实际情况修改）
vim .env
```

### 3. 一键启动

```bash
# 使用启动脚本（推荐）
./scripts/start.sh

# 或手动启动
docker-compose up -d
```

### 4. 验证部署

```bash
# 查看服务状态
docker-compose ps

# 查看应用日志
docker-compose logs -f hft_signals

# 访问 InfluxDB UI
open http://localhost:8086
```

## ⚙️ 详细配置

### 环境变量配置

创建 `.env` 文件并配置以下变量：

```bash
# Binance 配置
BINANCE_SYMBOL=BTCUSDT                         # 交易对
OUTPUT_INTERVAL=1                              # 输出间隔(秒)

# InfluxDB 配置
INFLUXDB_URL=http://influxdb:8086              # InfluxDB 地址
INFLUXDB_ORG=hft-org                           # 组织名称
INFLUXDB_BUCKET=hft-bucket                     # 数据桶名称
INFLUXDB_TOKEN=hft-super-secret-auth-token     # 访问令牌

# Redis 配置
REDIS_URL=redis://hft_redis_password@redis:6379  # Redis 连接字符串

# 日志配置
RUST_LOG=info                                  # 日志级别
RUST_BACKTRACE=1                              # 错误堆栈跟踪
```

### Docker Compose 配置详解

#### 服务定义

```yaml
version: '3.8'

services:
  # InfluxDB 时序数据库
  influxdb:
    image: influxdb:2.7
    container_name: hft_influxdb
    restart: unless-stopped
    ports:
      - "8086:8086"
    environment:
      - DOCKER_INFLUXDB_INIT_MODE=setup
      - DOCKER_INFLUXDB_INIT_USERNAME=admin
      - DOCKER_INFLUXDB_INIT_PASSWORD=hft_admin_password
      - DOCKER_INFLUXDB_INIT_ORG=hft-org
      - DOCKER_INFLUXDB_INIT_BUCKET=hft-bucket
      - DOCKER_INFLUXDB_INIT_ADMIN_TOKEN=hft-super-secret-auth-token
    volumes:
      - influxdb_data:/var/lib/influxdb2
      - influxdb_config:/etc/influxdb2
    networks:
      - hft_network
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8086/ping"]
      interval: 30s
      timeout: 10s
      retries: 5
      start_period: 30s

  # Redis 消息队列
  redis:
    image: redis:7-alpine
    container_name: hft_redis
    restart: unless-stopped
    ports:
      - "6379:6379"
    command: redis-server --appendonly yes --requirepass hft_redis_password
    volumes:
      - redis_data:/data
    networks:
      - hft_network
    healthcheck:
      test: ["CMD", "redis-cli", "--raw", "incr", "ping"]
      interval: 30s
      timeout: 10s
      retries: 5
      start_period: 10s

  # HFT 信号生成应用
  hft_signals:
    build:
      context: .
      dockerfile: Dockerfile
    container_name: hft_signals_app
    restart: unless-stopped
    depends_on:
      influxdb:
        condition: service_healthy
      redis:
        condition: service_healthy
    environment:
      - RUST_LOG=info
      - RUST_BACKTRACE=1
      - INFLUXDB_URL=http://influxdb:8086
      - INFLUXDB_ORG=hft-org
      - INFLUXDB_BUCKET=hft-bucket
      - INFLUXDB_TOKEN=hft-super-secret-auth-token
      - REDIS_URL=redis://hft_redis_password@redis:6379
      - BINANCE_SYMBOL=BTCUSDT
      - OUTPUT_INTERVAL=1
    networks:
      - hft_network
    volumes:
      - ./config:/app/config:ro
    healthcheck:
      test: ["CMD", "pgrep", "-f", "hft_signals"]
      interval: 30s
      timeout: 10s
      retries: 3
      start_period: 60s

networks:
  hft_network:
    driver: bridge
    ipam:
      config:
        - subnet: 172.20.0.0/16

volumes:
  influxdb_data:
    driver: local
  influxdb_config:
    driver: local
  redis_data:
    driver: local
```

### Dockerfile 配置详解

#### 主应用 Dockerfile

```dockerfile
# 多阶段构建 Dockerfile for Rust HFT Signals
FROM rust:1.75-slim as builder

# 安装必要的系统依赖
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# 设置工作目录
WORKDIR /app

# 复制 Cargo 文件
COPY Cargo.toml Cargo.lock ./

# 创建一个虚拟的 main.rs 来预编译依赖
RUN mkdir src && echo "fn main() {}" > src/main.rs
RUN cargo build --release --example comprehensive_factors_demo_containerized
RUN rm -rf src

# 复制源代码
COPY src ./src
COPY examples ./examples

# 构建应用（使用容器化版本）
RUN cargo build --release --example comprehensive_factors_demo_containerized

# 运行时镜像
FROM debian:bookworm-slim

# 安装运行时依赖
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

# 创建非 root 用户
RUN useradd -r -s /bin/false hftuser

# 设置工作目录
WORKDIR /app

# 从构建阶段复制二进制文件
COPY --from=builder /app/target/release/examples/comprehensive_factors_demo_containerized /app/hft_signals

# 创建配置目录
RUN mkdir -p /app/config && chown -R hftuser:hftuser /app

# 切换到非 root 用户
USER hftuser

# 暴露端口（如果需要）
EXPOSE 8080

# 设置环境变量
ENV RUST_LOG=info
ENV RUST_BACKTRACE=1

# 健康检查
HEALTHCHECK --interval=30s --timeout=10s --start-period=5s --retries=3 \
    CMD pgrep -f hft_signals || exit 1

# 启动应用
CMD ["./hft_signals"]
```

## 🔄 服务管理

### 启动服务

```bash
# 方式1: 使用启动脚本（推荐）
./scripts/start.sh

# 方式2: 手动启动所有服务
docker-compose up -d

# 方式3: 分步启动
docker-compose up -d influxdb redis  # 先启动基础服务
sleep 30                              # 等待服务就绪
docker-compose up -d hft_signals      # 启动主应用
```

### 停止服务

```bash
# 方式1: 使用停止脚本
./scripts/stop.sh

# 方式2: 手动停止
docker-compose down

# 方式3: 停止并清理数据卷
docker-compose down -v
```

### 重启服务

```bash
# 重启所有服务
docker-compose restart

# 重启特定服务
docker-compose restart hft_signals

# 重新构建并重启
docker-compose up -d --build hft_signals
```

### 查看服务状态

```bash
# 查看所有服务状态
docker-compose ps

# 查看服务详细信息
docker-compose ps -a

# 查看资源使用情况
docker stats
```

### 日志管理

```bash
# 方式1: 使用日志脚本（推荐）
./scripts/logs.sh

# 方式2: 查看所有服务日志
docker-compose logs -f

# 方式3: 查看特定服务日志
docker-compose logs -f hft_signals
docker-compose logs -f influxdb
docker-compose logs -f redis

# 查看最近的日志
docker-compose logs --tail=100 hft_signals

# 查看特定时间段的日志
docker-compose logs --since="2025-01-07T10:00:00" hft_signals
```

## 💾 数据管理

### 数据存储结构

#### InfluxDB 数据结构

**factors 表**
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

**market_price 表**
```
measurement: market_price
tags:
  - symbol: 交易对
  - deployment: 部署方式
fields:
  - price: 价格
timestamp: 纳秒时间戳
```

#### Redis 数据结构

**频道列表**
- `hft:factors:btcusdt` - BTC 因子数据
- `hft:factors:all` - 所有因子数据
- `hft:signals:btcusdt` - BTC 交易信号

**消息格式**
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

### 数据备份

#### InfluxDB 备份

```bash
# 创建备份
docker-compose exec influxdb influx backup /tmp/backup

# 复制备份到宿主机
docker cp $(docker-compose ps -q influxdb):/tmp/backup ./backup

# 恢复备份
docker-compose exec influxdb influx restore /tmp/backup
```

#### Redis 备份

```bash
# 创建 RDB 快照
docker-compose exec redis redis-cli -a hft_redis_password BGSAVE

# 复制 RDB 文件
docker cp $(docker-compose ps -q redis):/data/dump.rdb ./redis_backup.rdb

# 恢复数据
docker cp ./redis_backup.rdb $(docker-compose ps -q redis):/data/dump.rdb
docker-compose restart redis
```

### 数据清理

```bash
# 清理 InfluxDB 旧数据（保留最近7天）
docker-compose exec influxdb influx delete \
  --bucket hft-bucket \
  --start 1970-01-01T00:00:00Z \
  --stop $(date -d '7 days ago' -u +%Y-%m-%dT%H:%M:%SZ)

# 清理 Redis 数据
docker-compose exec redis redis-cli -a hft_redis_password FLUSHALL
```

## 📊 监控运维

### 服务监控

#### 健康检查

```bash
# 检查所有服务健康状态
docker-compose ps

# 检查特定服务健康状态
docker inspect --format='{{.State.Health.Status}}' hft_influxdb
docker inspect --format='{{.State.Health.Status}}' hft_redis
docker inspect --format='{{.State.Health.Status}}' hft_signals_app
```

#### 资源监控

```bash
# 查看容器资源使用情况
docker stats

# 查看磁盘使用情况
docker system df

# 查看网络使用情况
docker network ls
docker network inspect hft_network
```

### 性能监控

#### InfluxDB 查询示例

```sql
-- 查看最近1小时的因子数据
SELECT * FROM factors 
WHERE time >= now() - 1h

-- 查看价格冲击统计
SELECT mean(price_impact) * 10000 as avg_impact_bps
FROM factors 
WHERE time >= now() - 1h
GROUP BY time(1m)

-- 查看交易频率统计
SELECT count(*) as trade_count
FROM market_price
WHERE time >= now() - 1h
GROUP BY time(1m)

-- 查看因子分布
SELECT 
  mean(corrected_ofi) as avg_ofi,
  mean(vpin) as avg_vpin,
  mean(price_impact) * 10000 as avg_impact_bps,
  mean(liquidity) as avg_liquidity
FROM factors 
WHERE time >= now() - 1h
```

#### Redis 监控

```bash
# 连接 Redis 查看状态
docker-compose exec redis redis-cli -a hft_redis_password info

# 查看内存使用情况
docker-compose exec redis redis-cli -a hft_redis_password info memory

# 查看连接数
docker-compose exec redis redis-cli -a hft_redis_password info clients

# 监控发布订阅
docker-compose exec redis redis-cli -a hft_redis_password monitor

# 查看频道订阅情况
docker-compose exec redis redis-cli -a hft_redis_password pubsub channels
```

### 日志分析

#### 应用日志分析

```bash
# 查看错误日志
docker-compose logs hft_signals | grep ERROR

# 查看警告日志
docker-compose logs hft_signals | grep WARN

# 统计日志级别
docker-compose logs hft_signals | grep -E "(ERROR|WARN|INFO)" | \
  awk '{print $4}' | sort | uniq -c

# 查看连接状态
docker-compose logs hft_signals | grep "WebSocket"
```

#### 系统日志分析

```bash
# 查看 InfluxDB 日志
docker-compose logs influxdb | tail -100

# 查看 Redis 日志
docker-compose logs redis | tail -100

# 查看容器启动日志
docker-compose logs --since="1h" | grep "started"
```

## 🔧 故障排查

### 常见问题及解决方案

#### 1. 端口冲突

**问题**: 端口 8086 或 6379 已被占用

**解决方案**:
```bash
# 检查端口占用
lsof -i :8086
lsof -i :6379

# 停止占用端口的进程
sudo kill -9 <PID>

# 或修改 docker-compose.yml 中的端口映射
ports:
  - "8087:8086"  # 修改 InfluxDB 端口
  - "6380:6379"  # 修改 Redis 端口
```

#### 2. 内存不足

**问题**: 容器因内存不足被杀死

**解决方案**:
```bash
# 检查内存使用情况
free -h
docker stats

# 增加交换空间
sudo fallocate -l 2G /swapfile
sudo chmod 600 /swapfile
sudo mkswap /swapfile
sudo swapon /swapfile

# 限制容器内存使用
# 在 docker-compose.yml 中添加
deploy:
  resources:
    limits:
      memory: 1G
```

#### 3. 网络连接问题

**问题**: 容器间无法通信

**解决方案**:
```bash
# 检查网络配置
docker network ls
docker network inspect hft_network

# 测试容器间连通性
docker-compose exec hft_signals ping influxdb
docker-compose exec hft_signals ping redis

# 重建网络
docker-compose down
docker network prune
docker-compose up -d
```

#### 4. 数据库连接失败

**问题**: 应用无法连接到 InfluxDB 或 Redis

**解决方案**:
```bash
# 检查服务状态
docker-compose ps

# 检查健康检查状态
docker inspect --format='{{.State.Health.Status}}' hft_influxdb
docker inspect --format='{{.State.Health.Status}}' hft_redis

# 查看连接日志
docker-compose logs hft_signals | grep -E "(InfluxDB|Redis)"

# 手动测试连接
docker-compose exec hft_signals curl http://influxdb:8086/ping
docker-compose exec redis redis-cli -a hft_redis_password ping
```

#### 5. WebSocket 连接问题

**问题**: 无法连接到 Binance WebSocket

**解决方案**:
```bash
# 检查网络连接
docker-compose exec hft_signals ping stream.binance.com

# 检查防火墙设置
sudo ufw status

# 查看 WebSocket 连接日志
docker-compose logs hft_signals | grep "WebSocket"

# 测试 WebSocket 连接
docker-compose exec hft_signals curl -I https://stream.binance.com:9443
```

### 调试模式

#### 启用详细日志

```bash
# 修改环境变量
export RUST_LOG=debug
export RUST_BACKTRACE=full

# 重启服务
docker-compose restart hft_signals
```

#### 进入容器调试

```bash
# 进入应用容器
docker-compose exec hft_signals /bin/bash

# 进入 InfluxDB 容器
docker-compose exec influxdb /bin/bash

# 进入 Redis 容器
docker-compose exec redis /bin/sh
```

## 🚀 生产部署

### 安全配置

#### 1. 修改默认密码

```bash
# 修改 InfluxDB 密码
DOCKER_INFLUXDB_INIT_PASSWORD=your_secure_password

# 修改 Redis 密码
command: redis-server --appendonly yes --requirepass your_secure_password

# 修改 InfluxDB Token
DOCKER_INFLUXDB_INIT_ADMIN_TOKEN=your_secure_token
```

#### 2. 网络安全

```bash
# 限制端口访问（仅内网）
ports:
  - "127.0.0.1:8086:8086"  # 仅本地访问
  - "127.0.0.1:6379:6379"  # 仅本地访问

# 使用防火墙
sudo ufw allow from 192.168.1.0/24 to any port 8086
sudo ufw allow from 192.168.1.0/24 to any port 6379
```

#### 3. TLS 加密

```yaml
# 在 docker-compose.yml 中配置 TLS
influxdb:
  environment:
    - INFLUXDB_HTTP_HTTPS_ENABLED=true
    - INFLUXDB_HTTP_HTTPS_CERTIFICATE=/etc/ssl/influxdb.pem
    - INFLUXDB_HTTP_HTTPS_PRIVATE_KEY=/etc/ssl/influxdb-key.pem
  volumes:
    - ./ssl:/etc/ssl:ro
```

### 性能优化

#### 1. 资源限制

```yaml
# 在 docker-compose.yml 中添加资源限制
deploy:
  resources:
    limits:
      cpus: '2.0'
      memory: 4G
    reservations:
      cpus: '1.0'
      memory: 2G
```

#### 2. InfluxDB 优化

```yaml
influxdb:
  environment:
    - INFLUXDB_DATA_MAX_SERIES_PER_DATABASE=1000000
    - INFLUXDB_DATA_MAX_VALUES_PER_TAG=100000
    - INFLUXDB_HTTP_MAX_BODY_SIZE=25000000
```

#### 3. Redis 优化

```yaml
redis:
  command: redis-server --appendonly yes --requirepass your_password --maxmemory 2gb --maxmemory-policy allkeys-lru
```

### 高可用配置

#### 1. 使用 Docker Swarm

```bash
# 初始化 Swarm
docker swarm init

# 部署服务栈
docker stack deploy -c docker-compose.yml hft_stack

# 扩展服务
docker service scale hft_stack_hft_signals=3
```

#### 2. 数据备份策略

```bash
# 创建备份脚本
#!/bin/bash
DATE=$(date +%Y%m%d_%H%M%S)

# 备份 InfluxDB
docker-compose exec influxdb influx backup /tmp/backup_$DATE
docker cp $(docker-compose ps -q influxdb):/tmp/backup_$DATE ./backups/

# 备份 Redis
docker-compose exec redis redis-cli -a your_password BGSAVE
docker cp $(docker-compose ps -q redis):/data/dump.rdb ./backups/redis_$DATE.rdb

# 清理旧备份（保留7天）
find ./backups -name "*" -mtime +7 -delete
```

#### 3. 监控告警

```yaml
# 添加监控服务
prometheus:
  image: prom/prometheus
  ports:
    - "9090:9090"
  volumes:
    - ./prometheus.yml:/etc/prometheus/prometheus.yml

grafana:
  image: grafana/grafana
  ports:
    - "3000:3000"
  environment:
    - GF_SECURITY_ADMIN_PASSWORD=admin
```

### 部署检查清单

#### 部署前检查

- [ ] 服务器资源充足（CPU、内存、磁盘）
- [ ] Docker 和 Docker Compose 已安装
- [ ] 网络连接正常（能访问 Binance API）
- [ ] 防火墙配置正确
- [ ] 环境变量配置完成
- [ ] SSL 证书配置（如需要）

#### 部署后验证

- [ ] 所有容器正常启动
- [ ] 健康检查通过
- [ ] 应用日志无错误
- [ ] InfluxDB 数据写入正常
- [ ] Redis 消息发布正常
- [ ] WebSocket 连接稳定
- [ ] 监控指标正常

#### 运维检查

- [ ] 备份策略已实施
- [ ] 监控告警已配置
- [ ] 日志轮转已设置
- [ ] 性能基线已建立
- [ ] 故障恢复流程已测试

## 📞 技术支持

### 联系方式

- 项目仓库: [GitHub Repository]
- 问题反馈: [Issues]
- 文档更新: [Wiki]

### 版本信息

- 当前版本: v0.1.0
- 更新日期: 2025-01-07
- 兼容性: Docker >= 20.0, Docker Compose >= 2.0

---

**注意**: 本文档会随着项目发展持续更新，请定期检查最新版本。