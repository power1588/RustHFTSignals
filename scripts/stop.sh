#!/bin/bash

# HFT Signals 容器化停止脚本

set -e

echo "🛑 停止 HFT 高频交易信号系统..."

# 停止所有服务
echo "📦 停止容器服务..."
docker-compose down

# 可选：清理数据卷
read -p "是否清理数据卷？(y/N): " -n 1 -r
echo
if [[ $REPLY =~ ^[Yy]$ ]]; then
    echo "🗑️ 清理数据卷..."
    docker-compose down -v
    echo "✅ 数据卷已清理"
fi

# 可选：清理镜像
read -p "是否清理构建的镜像？(y/N): " -n 1 -r
echo
if [[ $REPLY =~ ^[Yy]$ ]]; then
    echo "🗑️ 清理镜像..."
    docker-compose down --rmi all
    echo "✅ 镜像已清理"
fi

echo "✅ 系统已停止"