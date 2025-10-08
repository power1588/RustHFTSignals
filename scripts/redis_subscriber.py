#!/usr/bin/env python3
"""
高频因子信号 Redis 订阅器
用于接收和显示来自 Rust HFT 应用的实时因子信号
"""

import redis
import json
import time
import sys
import os
from datetime import datetime
from typing import Dict, Any, Optional
import argparse
from dataclasses import dataclass
from colorama import init, Fore, Back, Style
import signal

# 初始化 colorama
init(autoreset=True)

@dataclass
class FactorSignal:
    """因子信号数据结构"""
    symbol: str
    timestamp: str
    factors: Dict[str, float]
    market_data: Dict[str, Any]
    risk_assessment: Dict[str, Any]

class HFTSignalSubscriber:
    """高频因子信号订阅器"""
    
    def __init__(self, redis_url: str = "redis://localhost:6379", symbol: str = "BTCUSDT"):
        """
        初始化订阅器
        
        Args:
            redis_url: Redis 连接URL
            symbol: 交易对符号
        """
        self.redis_url = redis_url
        self.symbol = symbol.upper()
        self.symbol_lower = symbol.lower()
        self.redis_client = None
        self.pubsub = None
        self.running = False
        self.message_count = 0
        self.start_time = None
        
        # 因子显示配置
        self.factor_configs = {
            "corrected_ofi": {
                "name": "修正版OFI",
                "emoji": "📊",
                "unit": "",
                "format": "{:.6f}",
                "thresholds": {"high": 0.1, "medium": 0.0, "low": -0.1}
            },
            "vpin": {
                "name": "VPIN毒性",
                "emoji": "🧪",
                "unit": "",
                "format": "{:.4f}",
                "thresholds": {"high": 0.7, "medium": 0.4, "low": 0.2}
            },
            "price_impact": {
                "name": "价格冲击",
                "emoji": "⚡",
                "unit": " bps",
                "format": "{:.2f}",
                "thresholds": {"high": 15.0, "medium": 8.0, "low": 3.0}
            },
            "liquidity": {
                "name": "流动性",
                "emoji": "💧",
                "unit": "",
                "format": "{:.2f}",
                "thresholds": {"high": 100.0, "medium": 50.0, "low": 10.0}
            },
            "order_book_slope": {
                "name": "订单簿斜率",
                "emoji": "📈",
                "unit": "",
                "format": "{:.2f}",
                "thresholds": {"high": 1000.0, "medium": 500.0, "low": 100.0}
            },
            "microstructure_noise": {
                "name": "微观结构噪音",
                "emoji": "🔊",
                "unit": "%",
                "format": "{:.1f}",
                "thresholds": {"high": 60.0, "medium": 30.0, "low": 10.0},
                "multiplier": 100.0
            },
            "order_book_imbalance": {
                "name": "订单簿不平衡",
                "emoji": "⚖️",
                "unit": "%",
                "format": "{:.1f}",
                "thresholds": {"high": 20.0, "medium": 5.0, "low": -5.0},
                "multiplier": 100.0
            }
        }
    
    def connect(self) -> bool:
        """连接到 Redis"""
        try:
            self.redis_client = redis.from_url(self.redis_url, decode_responses=True)
            # 测试连接
            self.redis_client.ping()
            self.pubsub = self.redis_client.pubsub()
            print(f"{Fore.GREEN}✅ 成功连接到 Redis: {self.redis_url}")
            return True
        except Exception as e:
            print(f"{Fore.RED}❌ Redis 连接失败: {e}")
            return False
    
    def subscribe_to_channels(self):
        """订阅相关频道"""
        channels = [
            f"hft:factors:{self.symbol_lower}",
            f"hft:signals:{self.symbol_lower}",
            "hft:factors:all"
        ]
        
        for channel in channels:
            self.pubsub.subscribe(channel)
            print(f"{Fore.CYAN}📡 订阅频道: {channel}")
    
    def get_factor_color(self, factor_name: str, value: float) -> str:
        """根据因子值获取颜色"""
        config = self.factor_configs.get(factor_name, {})
        thresholds = config.get("thresholds", {})
        
        if not thresholds:
            return Fore.WHITE
        
        # 应用倍数（如百分比转换）
        display_value = value * config.get("multiplier", 1.0)
        
        if factor_name == "order_book_imbalance":
            # 不平衡因子：正值绿色，负值红色
            if abs(display_value) > thresholds.get("high", 20.0):
                return Fore.RED if display_value < 0 else Fore.GREEN
            elif abs(display_value) > thresholds.get("medium", 5.0):
                return Fore.YELLOW
            else:
                return Fore.WHITE
        elif factor_name in ["vpin", "price_impact", "microstructure_noise"]:
            # 这些因子：值越高越危险（红色）
            if display_value > thresholds.get("high", 100):
                return Fore.RED
            elif display_value > thresholds.get("medium", 50):
                return Fore.YELLOW
            else:
                return Fore.GREEN
        else:
            # OFI等：根据正负值判断
            if abs(display_value) > thresholds.get("high", 0.1):
                return Fore.RED if display_value < 0 else Fore.GREEN
            elif abs(display_value) > thresholds.get("medium", 0.05):
                return Fore.YELLOW
            else:
                return Fore.WHITE
    
    def format_factor_value(self, factor_name: str, value: float) -> str:
        """格式化因子值"""
        config = self.factor_configs.get(factor_name, {})
        multiplier = config.get("multiplier", 1.0)
        format_str = config.get("format", "{:.4f}")
        unit = config.get("unit", "")
        
        display_value = value * multiplier
        return format_str.format(display_value) + unit
    
    def display_signal(self, signal_data: Dict[str, Any]):
        """显示因子信号"""
        try:
            # 解析信号数据
            symbol = signal_data.get("symbol", "UNKNOWN")
            timestamp = signal_data.get("timestamp", "")
            factors = signal_data.get("factors", {})
            market_data = signal_data.get("market_data", {})
            risk_assessment = signal_data.get("risk_assessment", {})
            
            # 清屏并显示标题
            os.system('clear' if os.name == 'posix' else 'cls')
            
            print("╔" + "═" * 78 + "╗")
            print(f"║{Fore.CYAN}{Style.BRIGHT}{'🚀 高频因子信号监控系统':^76}{Style.RESET_ALL}║")
            print("╠" + "═" * 78 + "╣")
            
            # 基本信息
            dt = datetime.fromisoformat(timestamp.replace('Z', '+00:00')) if timestamp else datetime.now()
            print(f"║ 时间: {Fore.WHITE}{dt.strftime('%Y-%m-%d %H:%M:%S.%f')[:-3]}{Style.RESET_ALL}")
            print(f"║ 交易对: {Fore.YELLOW}{symbol}{Style.RESET_ALL} | 消息数: {Fore.GREEN}{self.message_count}{Style.RESET_ALL}")
            
            # 市场数据
            if market_data:
                price = market_data.get("price", 0.0)
                quantity = market_data.get("quantity", 0.0)
                trade_count = market_data.get("trade_count", 0)
                trade_frequency = market_data.get("trade_frequency", 0.0)
                
                print("╠" + "═" * 78 + "╣")
                print(f"║ 💰 价格: ${Fore.YELLOW}{price:,.2f}{Style.RESET_ALL} | 📈 成交量: {Fore.CYAN}{quantity:.6f}{Style.RESET_ALL} BTC")
                print(f"║ 📊 交易数: {Fore.GREEN}{trade_count}{Style.RESET_ALL} | 🔄 频率: {Fore.MAGENTA}{trade_frequency:.2f}{Style.RESET_ALL} 笔/秒")
            
            print("╠" + "═" * 78 + "╣")
            print(f"║{Fore.CYAN}{Style.BRIGHT}{'🔬 实时高频因子分析':^76}{Style.RESET_ALL}║")
            print("╠" + "═" * 78 + "╣")
            
            # 显示因子
            if factors:
                for factor_name, value in factors.items():
                    config = self.factor_configs.get(factor_name, {})
                    emoji = config.get("emoji", "📋")
                    name = config.get("name", factor_name)
                    color = self.get_factor_color(factor_name, value)
                    formatted_value = self.format_factor_value(factor_name, value)
                    
                    print(f"║ {emoji} {name}: {color}{formatted_value}{Style.RESET_ALL}")
            else:
                print(f"║ {Fore.YELLOW}⏳ 等待因子数据...{Style.RESET_ALL}")
            
            # 风险评估
            if risk_assessment:
                print("╠" + "═" * 78 + "╣")
                print(f"║{Fore.CYAN}{Style.BRIGHT}{'🎯 风险评估':^76}{Style.RESET_ALL}║")
                print("╠" + "═" * 78 + "╣")
                
                overall_rating = risk_assessment.get("overall_rating", "未知")
                risk_factors = risk_assessment.get("risk_factors", [])
                positive_factors = risk_assessment.get("positive_factors", [])
                
                print(f"║ 🎯 综合评级: {Fore.WHITE}{overall_rating}{Style.RESET_ALL}")
                
                if risk_factors:
                    print(f"║ ⚠️  风险提示:")
                    for i, risk in enumerate(risk_factors[:3], 1):  # 最多显示3个
                        print(f"║    {i}. {Fore.RED}{risk}{Style.RESET_ALL}")
                
                if positive_factors:
                    print(f"║ ✅ 积极信号:")
                    for i, positive in enumerate(positive_factors[:3], 1):  # 最多显示3个
                        print(f"║    {i}. {Fore.GREEN}{positive}{Style.RESET_ALL}")
            
            print("╚" + "═" * 78 + "╝")
            
            # 运行统计
            if self.start_time:
                runtime = time.time() - self.start_time
                print(f"\n📊 运行统计: 消息数 {Fore.GREEN}{self.message_count}{Style.RESET_ALL} | "
                      f"运行时长 {Fore.CYAN}{runtime:.1f}s{Style.RESET_ALL} | "
                      f"频率 {Fore.MAGENTA}{self.message_count/runtime:.2f}{Style.RESET_ALL} msg/s")
            
            print(f"\n💡 提示: 按 {Fore.RED}Ctrl+C{Style.RESET_ALL} 停止监控")
            
        except Exception as e:
            print(f"{Fore.RED}❌ 显示信号时出错: {e}{Style.RESET_ALL}")
    
    def handle_message(self, message):
        """处理接收到的消息"""
        try:
            if message['type'] == 'message':
                self.message_count += 1
                
                # 解析 JSON 数据
                signal_data = json.loads(message['data'])
                
                # 显示信号
                self.display_signal(signal_data)
                
        except json.JSONDecodeError as e:
            print(f"{Fore.RED}❌ JSON 解析错误: {e}{Style.RESET_ALL}")
        except Exception as e:
            print(f"{Fore.RED}❌ 处理消息时出错: {e}{Style.RESET_ALL}")
    
    def start_listening(self):
        """开始监听消息"""
        if not self.connect():
            return False
        
        self.subscribe_to_channels()
        self.running = True
        self.start_time = time.time()
        
        print(f"\n{Fore.GREEN}🎧 开始监听高频因子信号...")
        print(f"{Fore.CYAN}📊 交易对: {self.symbol}")
        print(f"{Fore.YELLOW}⏰ 开始时间: {datetime.now().strftime('%Y-%m-%d %H:%M:%S')}")
        print(f"{Fore.MAGENTA}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━{Style.RESET_ALL}")
        
        try:
            for message in self.pubsub.listen():
                if not self.running:
                    break
                self.handle_message(message)
        except KeyboardInterrupt:
            print(f"\n{Fore.YELLOW}⏹️  收到停止信号，正在关闭...{Style.RESET_ALL}")
        except Exception as e:
            print(f"\n{Fore.RED}❌ 监听过程中出错: {e}{Style.RESET_ALL}")
        finally:
            self.stop()
    
    def stop(self):
        """停止监听"""
        self.running = False
        if self.pubsub:
            self.pubsub.close()
        if self.redis_client:
            self.redis_client.close()
        
        if self.start_time:
            runtime = time.time() - self.start_time
            print(f"\n📊 会话统计:")
            print(f"   📨 总消息数: {Fore.GREEN}{self.message_count}{Style.RESET_ALL}")
            print(f"   ⏱️  运行时长: {Fore.CYAN}{runtime:.1f}s{Style.RESET_ALL}")
            if runtime > 0:
                print(f"   📈 平均频率: {Fore.MAGENTA}{self.message_count/runtime:.2f}{Style.RESET_ALL} msg/s")
        
        print(f"{Fore.GREEN}👋 高频因子监控已停止{Style.RESET_ALL}")

def signal_handler(signum, frame):
    """信号处理器"""
    print(f"\n{Fore.YELLOW}⏹️  收到停止信号 ({signum})，正在关闭...{Style.RESET_ALL}")
    sys.exit(0)

def main():
    """主函数"""
    parser = argparse.ArgumentParser(description="高频因子信号 Redis 订阅器")
    parser.add_argument("--redis-url", default="redis://localhost:6379", 
                       help="Redis 连接URL (默认: redis://localhost:6379)")
    parser.add_argument("--symbol", default="BTCUSDT", 
                       help="交易对符号 (默认: BTCUSDT)")
    parser.add_argument("--test", action="store_true", 
                       help="测试 Redis 连接")
    
    args = parser.parse_args()
    
    # 注册信号处理器
    signal.signal(signal.SIGINT, signal_handler)
    signal.signal(signal.SIGTERM, signal_handler)
    
    # 创建订阅器
    subscriber = HFTSignalSubscriber(args.redis_url, args.symbol)
    
    if args.test:
        # 测试连接
        print(f"{Fore.CYAN}🔧 测试 Redis 连接...{Style.RESET_ALL}")
        if subscriber.connect():
            print(f"{Fore.GREEN}✅ Redis 连接测试成功！{Style.RESET_ALL}")
            
            # 测试获取最新数据
            try:
                key = f"hft:latest:{args.symbol.lower()}"
                latest_data = subscriber.redis_client.get(key)
                if latest_data:
                    print(f"{Fore.GREEN}📊 发现最新数据: {len(latest_data)} 字符{Style.RESET_ALL}")
                    signal_data = json.loads(latest_data)
                    subscriber.display_signal(signal_data)
                else:
                    print(f"{Fore.YELLOW}⚠️  暂无最新数据 (key: {key}){Style.RESET_ALL}")
            except Exception as e:
                print(f"{Fore.RED}❌ 获取最新数据失败: {e}{Style.RESET_ALL}")
            
            subscriber.stop()
        else:
            print(f"{Fore.RED}❌ Redis 连接测试失败！{Style.RESET_ALL}")
            sys.exit(1)
    else:
        # 开始监听
        subscriber.start_listening()

if __name__ == "__main__":
    main()