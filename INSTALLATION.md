# RustHFTSignals 快速安装指南

本文档提供 RustHFTSignals 高频交易信号系统的快速安装步骤，适用于新服务器的快速部署。

## 🎯 一键安装脚本

### 自动安装脚本

```bash
#!/bin/bash
# RustHFTSignals 一键安装脚本

set -e

echo "🚀 开始安装 RustHFTSignals 高频交易系统..."

# 1. 检查系统要求
check_requirements() {
    echo "📋 检查系统要求..."
    
    # 检查操作系统
    if [[ "$OSTYPE" == "linux-gnu"* ]]; then
        echo "✅ 操作系统: Linux"
    elif [[ "$OSTYPE" == "darwin"* ]]; then
        echo "✅ 操作系统: macOS"
    else
        echo "❌ 不支持的操作系统: $OSTYPE"
        exit 1
    fi
    
    # 检查内存
    if [[ "$OSTYPE" == "linux-gnu"* ]]; then
        MEM_GB=$(free -g | awk '/^Mem:/{print $2}')
    else
        MEM_GB=$(sysctl -n hw.memsize | awk '{print int($1/1024/1024/1024)}')
    fi
    
    if [ "$MEM_GB" -lt 4 ]; then
        echo "⚠️  警告: 内存不足 4GB，可能影响性能"
    else
        echo "✅ 内存: ${MEM_GB}GB"
    fi
    
    # 检查磁盘空间
    DISK_GB=$(df -BG . | awk 'NR==2 {print int($4)}')
    if [ "$DISK_GB" -lt 20 ]; then
        echo "❌ 磁盘空间不足 20GB"
        exit 1
    else
        echo "✅ 磁盘空间: ${DISK_GB}GB"
    fi
}

# 2. 安装 Docker
install_docker() {
    echo "🐳 安装 Docker..."
    
    if command -v docker &> /dev/null; then
        echo "✅ Docker 已安装: $(docker --version)"
        return
    fi
    
    if [[ "$OSTYPE" == "linux-gnu"* ]]; then
        # Linux 安装 Docker
        curl -fsSL https://get.docker.com -o get-docker.sh
        sudo sh get-docker.sh
        sudo usermod -aG docker $USER
        rm get-docker.sh
        
        # 安装 Docker Compose
        sudo curl -L "https://github.com/docker/compose/releases/latest/download/docker-compose-$(uname -s)-$(uname -m)" -o /usr/local/bin/docker-compose
        sudo chmod +x /usr/local/bin/docker-compose
        
    elif [[ "$OSTYPE" == "darwin"* ]]; then
        # macOS 安装 Docker Desktop
        echo "请手动安装 Docker Desktop for Mac:"
        echo "https://docs.docker.com/desktop/mac/install/"
        echo "安装完成后重新运行此脚本"
        exit 1
    fi
    
    echo "✅ Docker 安装完成"
    echo "⚠️  请重新登录或运行 'newgrp docker' 后继续"
}

# 3. 克隆项目
clone_project() {
    echo "📥 克隆项目代码..."
    
    if [ -d "RustHFTSignals" ]; then
        echo "📁 项目目录已存在，更新代码..."
        cd RustHFTSignals
        git pull origin develop
    else
        echo "📥 克隆项目..."
        # 替换为实际的仓库地址
        git clone https://github.com/your-username/RustHFTSignals.git
        cd RustHFTSignals
        git checkout develop
    fi
    
    echo "✅ 项目代码准备完成"
}

# 4. 配置环境
setup_environment() {
    echo "⚙️ 配置环境..."
    
    # 复制环境配置文件
    if [ ! -f ".env" ]; then
        cp .env.example .env
        echo "📝 已创建 .env 配置文件"
        echo "⚠️  请根据需要修改 .env 文件中的配置"
    else
        echo "✅ .env 配置文件已存在"
    fi
    
    # 设置脚本权限
    chmod +x scripts/*.sh
    echo "✅ 脚本权限设置完成"
}

# 5. 启动服务
start_services() {
    echo "🚀 启动服务..."
    
    # 检查 Docker 是否运行
    if ! docker info > /dev/null 2>&1; then
        echo "❌ Docker 未运行，请启动 Docker 后重试"
        exit 1
    fi
    
    # 启动服务
    ./scripts/start.sh
    
    echo "✅ 服务启动完成"
}

# 6. 验证安装
verify_installation() {
    echo "🔍 验证安装..."
    
    sleep 30  # 等待服务启动
    
    # 检查服务状态
    if docker-compose ps | grep -q "Up"; then
        echo "✅ 容器服务正常运行"
    else
        echo "❌ 容器服务启动失败"
        docker-compose ps
        exit 1
    fi
    
    # 检查应用日志
    if docker-compose logs hft_signals | grep -q "WebSocket连接成功"; then
        echo "✅ 应用连接正常"
    else
        echo "⚠️  应用可能还在启动中，请稍后检查日志"
    fi
    
    echo "🎉 安装验证完成！"
}

# 主安装流程
main() {
    check_requirements
    install_docker
    clone_project
    setup_environment
    start_services
    verify_installation
    
    echo ""
    echo "🎉 RustHFTSignals 安装完成！"
    echo ""
    echo "📊 访问地址:"
    echo "   InfluxDB UI: http://localhost:8086"
    echo "   用户名: admin"
    echo "   密码: hft_admin_password"
    echo ""
    echo "📝 常用命令:"
    echo "   查看日志: ./scripts/logs.sh"
    echo "   停止服务: ./scripts/stop.sh"
    echo "   重启服务: docker-compose restart"
    echo ""
    echo "📖 详细文档: README_DOCKER.md"
}

# 执行安装
main "$@"
```

## 📋 手动安装步骤

### 1. 系统准备

#### 检查系统要求

```bash
# 检查操作系统
uname -a

# 检查内存（至少 4GB）
free -h

# 检查磁盘空间（至少 20GB）
df -h

# 检查网络连接
ping -c 3 google.com
```

#### 安装必要软件

**Ubuntu/Debian:**
```bash
# 更新系统
sudo apt update && sudo apt upgrade -y

# 安装基础工具
sudo apt install -y curl wget git vim

# 安装 Docker
curl -fsSL https://get.docker.com -o get-docker.sh
sudo sh get-docker.sh
sudo usermod -aG docker $USER

# 安装 Docker Compose
sudo curl -L "https://github.com/docker/compose/releases/latest/download/docker-compose-$(uname -s)-$(uname -m)" -o /usr/local/bin/docker-compose
sudo chmod +x /usr/local/bin/docker-compose

# 重新登录以应用用户组更改
newgrp docker
```

**CentOS/RHEL:**
```bash
# 更新系统
sudo yum update -y

# 安装基础工具
sudo yum install -y curl wget git vim

# 安装 Docker
sudo yum install -y yum-utils
sudo yum-config-manager --add-repo https://download.docker.com/linux/centos/docker-ce.repo
sudo yum install -y docker-ce docker-ce-cli containerd.io
sudo systemctl start docker
sudo systemctl enable docker
sudo usermod -aG docker $USER

# 安装 Docker Compose
sudo curl -L "https://github.com/docker/compose/releases/latest/download/docker-compose-$(uname -s)-$(uname -m)" -o /usr/local/bin/docker-compose
sudo chmod +x /usr/local/bin/docker-compose
```

**macOS:**
```bash
# 安装 Homebrew（如果未安装）
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"

# 安装 Docker Desktop
brew install --cask docker

# 启动 Docker Desktop
open /Applications/Docker.app
```

### 2. 获取项目代码

```bash
# 克隆项目（替换为实际仓库地址）
git clone https://github.com/your-username/RustHFTSignals.git
cd RustHFTSignals

# 切换到开发分支
git checkout develop

# 查看项目结构
ls -la
```

### 3. 环境配置

```bash
# 复制环境配置文件
cp .env.example .env

# 编辑配置文件
vim .env
```

**重要配置项:**
```bash
# 交易对设置
BINANCE_SYMBOL=BTCUSDT

# 输出频率（秒）
OUTPUT_INTERVAL=1

# InfluxDB 配置
INFLUXDB_URL=http://influxdb:8086
INFLUXDB_ORG=hft-org
INFLUXDB_BUCKET=hft-bucket
INFLUXDB_TOKEN=hft-super-secret-auth-token

# Redis 配置
REDIS_URL=redis://hft_redis_password@redis:6379

# 日志级别
RUST_LOG=info
```

### 4. 启动服务

```bash
# 设置脚本权限
chmod +x scripts/*.sh

# 启动所有服务
./scripts/start.sh

# 或手动启动
docker-compose up -d
```

### 5. 验证安装

```bash
# 检查服务状态
docker-compose ps

# 查看应用日志
docker-compose logs -f hft_signals

# 检查 InfluxDB 连接
curl http://localhost:8086/ping

# 检查 Redis 连接
docker-compose exec redis redis-cli -a hft_redis_password ping
```

## 🔧 配置说明

### 环境变量详解

| 变量名 | 说明 | 默认值 | 必填 |
|--------|------|--------|------|
| `BINANCE_SYMBOL` | 交易对 | BTCUSDT | 是 |
| `OUTPUT_INTERVAL` | 输出间隔(秒) | 1 | 是 |
| `INFLUXDB_URL` | InfluxDB 地址 | http://influxdb:8086 | 是 |
| `INFLUXDB_ORG` | InfluxDB 组织 | hft-org | 是 |
| `INFLUXDB_BUCKET` | InfluxDB 桶 | hft-bucket | 是 |
| `INFLUXDB_TOKEN` | InfluxDB 令牌 | hft-super-secret-auth-token | 是 |
| `REDIS_URL` | Redis 连接字符串 | redis://hft_redis_password@redis:6379 | 是 |
| `RUST_LOG` | 日志级别 | info | 否 |
| `RUST_BACKTRACE` | 错误堆栈 | 1 | 否 |

### 端口配置

| 服务 | 内部端口 | 外部端口 | 说明 |
|------|----------|----------|------|
| InfluxDB | 8086 | 8086 | Web UI 和 API |
| Redis | 6379 | 6379 | 数据库连接 |
| HFT Signals | - | - | 无外部端口 |

### 数据卷配置

| 卷名 | 挂载点 | 说明 |
|------|--------|------|
| `influxdb_data` | `/var/lib/influxdb2` | InfluxDB 数据 |
| `influxdb_config` | `/etc/influxdb2` | InfluxDB 配置 |
| `redis_data` | `/data` | Redis 数据 |

## 🚀 快速命令

### 服务管理

```bash
# 启动服务
./scripts/start.sh

# 停止服务
./scripts/stop.sh

# 查看日志
./scripts/logs.sh

# 重启服务
docker-compose restart

# 查看状态
docker-compose ps
```

### 数据管理

```bash
# 备份 InfluxDB
docker-compose exec influxdb influx backup /tmp/backup
docker cp $(docker-compose ps -q influxdb):/tmp/backup ./backup

# 备份 Redis
docker-compose exec redis redis-cli -a hft_redis_password BGSAVE
docker cp $(docker-compose ps -q redis):/data/dump.rdb ./redis_backup.rdb

# 清理数据
docker-compose down -v
```

### 监控命令

```bash
# 查看资源使用
docker stats

# 查看网络
docker network ls

# 查看磁盘使用
docker system df

# 清理系统
docker system prune -a
```

## 🔍 故障排查

### 常见问题

1. **端口被占用**
   ```bash
   # 查找占用进程
   lsof -i :8086
   lsof -i :6379
   
   # 杀死进程
   sudo kill -9 <PID>
   ```

2. **内存不足**
   ```bash
   # 检查内存
   free -h
   
   # 添加交换空间
   sudo fallocate -l 2G /swapfile
   sudo chmod 600 /swapfile
   sudo mkswap /swapfile
   sudo swapon /swapfile
   ```

3. **Docker 权限问题**
   ```bash
   # 添加用户到 docker 组
   sudo usermod -aG docker $USER
   newgrp docker
   ```

4. **网络连接问题**
   ```bash
   # 测试网络连接
   ping stream.binance.com
   curl -I https://stream.binance.com:9443
   ```

### 日志分析

```bash
# 查看错误日志
docker-compose logs hft_signals | grep ERROR

# 查看连接日志
docker-compose logs hft_signals | grep WebSocket

# 查看系统日志
journalctl -u docker.service
```

## 📞 获取帮助

### 文档资源

- [完整部署指南](DEPLOYMENT_GUIDE.md)
- [Docker 部署文档](README_DOCKER.md)
- [项目说明](README.md)
- [更新日志](CHANGELOG.md)

### 支持渠道

- GitHub Issues: 报告问题和功能请求
- 项目 Wiki: 查看详细文档
- 社区讨论: 技术交流和经验分享

---

**快速开始**: 运行 `./scripts/start.sh` 即可启动完整系统！