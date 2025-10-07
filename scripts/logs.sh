#!/bin/bash

# HFT Signals 日志查看脚本

echo "📋 HFT 系统日志查看工具"
echo ""

# 显示可用的服务
echo "可用服务:"
echo "  1) hft_signals    - HFT 信号生成应用"
echo "  2) influxdb       - InfluxDB 数据库"
echo "  3) redis          - Redis 消息队列"
echo "  4) redis_subscriber - Redis 订阅者 (如果启用)"
echo "  5) all            - 所有服务"
echo ""

# 读取用户选择
read -p "请选择要查看的服务 (1-5): " choice

case $choice in
    1)
        echo "📊 查看 HFT 信号生成应用日志..."
        docker-compose logs -f hft_signals
        ;;
    2)
        echo "🗄️ 查看 InfluxDB 日志..."
        docker-compose logs -f influxdb
        ;;
    3)
        echo "📡 查看 Redis 日志..."
        docker-compose logs -f redis
        ;;
    4)
        echo "📨 查看 Redis 订阅者日志..."
        docker-compose logs -f redis_subscriber
        ;;
    5)
        echo "📋 查看所有服务日志..."
        docker-compose logs -f
        ;;
    *)
        echo "❌ 无效选择"
        exit 1
        ;;
esac