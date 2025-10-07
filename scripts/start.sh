#!/bin/bash

# HFT Signals 容器化启动脚本

set -e

echo "🚀 启动 HFT 高频交易信号系统..."

# 检查 Docker 是否运行
if ! docker info > /dev/null 2>&1; then
    echo "❌ Docker 未运行，请先启动 Docker"
    exit 1
fi

# 检查 docker-compose 是否可用
if ! command -v docker-compose &> /dev/null; then
    echo "❌ docker-compose 未安装"
    exit 1
fi

# 创建 .env 文件（如果不存在）
if [ ! -f .env ]; then
    echo "📝 创建 .env 配置文件..."
    cp .env.example .env
    echo "✅ 请编辑 .env 文件配置您的环境变量"
fi

# 构建镜像
echo "🔨 构建 Docker 镜像..."
docker-compose build

# 启动服务
echo "🐳 启动容器服务..."
docker-compose up -d influxdb redis

# 等待服务就绪
echo "⏳ 等待 InfluxDB 和 Redis 服务启动..."
sleep 30

# 检查服务状态
echo "🔍 检查服务状态..."
docker-compose ps

# 启动 HFT 应用
echo "🚀 启动 HFT 信号生成应用..."
docker-compose up -d hft_signals

echo "✅ 系统启动完成！"
echo ""
echo "📊 服务访问地址:"
echo "   InfluxDB UI: http://localhost:8086"
echo "   Redis: localhost:6379"
echo ""
echo "📝 查看日志:"
echo "   docker-compose logs -f hft_signals"
echo ""
echo "🛑 停止服务:"
echo "   docker-compose down"
echo ""
echo "📡 启动订阅者 (可选):"
echo "   docker-compose --profile subscriber up -d redis_subscriber"