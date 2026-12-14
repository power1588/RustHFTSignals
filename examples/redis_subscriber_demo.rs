use futures::StreamExt;
use redis::AsyncCommands;
use serde_json::Value;
use tokio::time::{sleep, Duration};
use log::{info, warn, error};
use std::env;
use std::error::Error;

/// Redis 订阅者 - 接收高频因子信号
pub struct RedisSubscriber {
    redis_client: redis::Client,
    channels: Vec<String>,
}

impl RedisSubscriber {
    pub async fn new() -> Result<Self, Box<dyn Error>> {
        let redis_url = env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".to_string());
        let redis_client = redis::Client::open(redis_url)?;

        // 订阅的频道列表
        let channels = vec![
            "hft:factors:btcusdt".to_string(),
            "hft:factors:all".to_string(),
            "hft:signals:btcusdt".to_string(),
        ];

        Ok(Self {
            redis_client,
            channels,
        })
    }

    pub async fn start_subscribing(&self) -> Result<(), Box<dyn Error>> {
        info!("🔔 启动 Redis 订阅者...");
        info!("📡 订阅频道: {:?}", self.channels);

        loop {
            match self.subscribe_to_channels().await {
                Ok(_) => warn!("订阅连接正常关闭，准备重连..."),
                Err(e) => {
                    error!("订阅连接错误: {}，5秒后重连...", e);
                    sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    async fn subscribe_to_channels(&self) -> Result<(), Box<dyn Error>> {
        let mut conn = self.redis_client.get_async_connection().await?;
        let mut pubsub = conn.into_pubsub();

        // 订阅所有频道
        for channel in &self.channels {
            pubsub.subscribe(channel).await?;
            info!("✅ 已订阅频道: {}", channel);
        }

        // 监听消息
        loop {
            let msg = pubsub.on_message().next().await;
            if let Some(msg) = msg {
                self.handle_message(&msg).await;
            }
        }
    }

    async fn handle_message(&self, msg: &redis::Msg) {
        let channel = msg.get_channel_name();
        let payload: String = match msg.get_payload() {
            Ok(payload) => payload,
            Err(e) => {
                warn!("无法解析消息载荷: {}", e);
                return;
            }
        };

        // 解析 JSON 消息
        match serde_json::from_str::<Value>(&payload) {
            Ok(data) => {
                self.process_factor_signal(channel, &data).await;
            }
            Err(e) => {
                warn!("JSON 解析失败: {}", e);
            }
        }
    }

    async fn process_factor_signal(&self, channel: &str, data: &Value) {
        // 清屏并显示接收到的信号
        print!("\x1B[2J\x1B[1;1H");
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                    📡 Redis 订阅者 - 高频因子信号接收                        ║");
        println!("╠══════════════════════════════════════════════════════════════════════════════╣");
        println!("║ 频道: {}                                                    ║", channel);
        println!("║ 时间: {}                                              ║", 
                 chrono::Utc::now().format("%Y-%m-%d %H:%M:%S%.3f"));
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();

        // 显示基本信息
        if let Some(symbol) = data.get("symbol").and_then(|v| v.as_str()) {
            println!("🔸 交易对: {}", symbol);
        }

        if let Some(timestamp) = data.get("timestamp").and_then(|v| v.as_str()) {
            println!("🔸 时间戳: {}", timestamp);
        }

        // 显示因子数据
        if let Some(factors) = data.get("factors").and_then(|v| v.as_object()) {
            println!("\n📊 高频因子数据:");
            for (name, value) in factors {
                if let Some(val) = value.as_f64() {
                    let emoji = match name.as_str() {
                        "corrected_ofi" => "📊",
                        "vpin" => "🧪",
                        "price_impact" => "⚡",
                        "liquidity" => "💧",
                        "order_book_slope" => "📈",
                        "microstructure_noise" => "🔊",
                        _ => "📋",
                    };
                    
                    let display_name = match name.as_str() {
                        "corrected_ofi" => "修正版OFI",
                        "vpin" => "VPIN毒性",
                        "price_impact" => "价格冲击",
                        "liquidity" => "流动性",
                        "order_book_slope" => "订单簿斜率",
                        "microstructure_noise" => "微观结构噪音",
                        _ => name,
                    };

                    if name == "price_impact" {
                        println!("   {} {}: {:.2} bps", emoji, display_name, val * 10000.0);
                    } else if name == "microstructure_noise" {
                        println!("   {} {}: {:.1}%", emoji, display_name, val * 100.0);
                    } else {
                        println!("   {} {}: {:.6}", emoji, display_name, val);
                    }
                }
            }
        }

        // 显示市场数据
        if let Some(market_data) = data.get("market_data").and_then(|v| v.as_object()) {
            println!("\n💹 市场快照:");
            if let Some(price) = market_data.get("price").and_then(|v| v.as_f64()) {
                println!("   💰 价格: ${:.2}", price);
            }
            if let Some(quantity) = market_data.get("quantity").and_then(|v| v.as_f64()) {
                println!("   📈 成交量: {:.6} BTC", quantity);
            }
            if let Some(trade_count) = market_data.get("trade_count").and_then(|v| v.as_u64()) {
                println!("   📊 交易笔数: {}", trade_count);
            }
            if let Some(frequency) = market_data.get("trade_frequency").and_then(|v| v.as_f64()) {
                println!("   🔄 交易频率: {:.2} 笔/秒", frequency);
            }
        }

        // 显示风险评估
        if let Some(risk_assessment) = data.get("risk_assessment").and_then(|v| v.as_object()) {
            println!("\n🎯 风险评估:");
            if let Some(rating) = risk_assessment.get("overall_rating").and_then(|v| v.as_str()) {
                println!("   📊 综合评级: {}", rating);
            }

            if let Some(risk_factors) = risk_assessment.get("risk_factors").and_then(|v| v.as_array()) {
                if !risk_factors.is_empty() {
                    println!("   ⚠️ 风险因素:");
                    for (i, factor) in risk_factors.iter().enumerate() {
                        if let Some(factor_str) = factor.as_str() {
                            println!("      {}. {}", i + 1, factor_str);
                        }
                    }
                }
            }

            if let Some(positive_factors) = risk_assessment.get("positive_factors").and_then(|v| v.as_array()) {
                if !positive_factors.is_empty() {
                    println!("   ✅ 积极信号:");
                    for (i, factor) in positive_factors.iter().enumerate() {
                        if let Some(factor_str) = factor.as_str() {
                            println!("      {}. {}", i + 1, factor_str);
                        }
                    }
                }
            }
        }

        println!();
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("📡 等待下一个信号... | 按 Ctrl+C 停止订阅");
        println!();

        // 这里可以添加具体的交易逻辑
        self.execute_trading_logic(data).await;
    }

    async fn execute_trading_logic(&self, _signal_data: &Value) {
        // 这里可以实现具体的交易策略逻辑
        // 例如：
        // 1. 根据因子信号生成交易决策
        // 2. 风险管理和仓位控制
        // 3. 发送交易指令到交易所
        // 4. 记录交易日志
        
        // 示例：简单的信号处理
        info!("🤖 处理交易信号...");
        
        // 模拟处理延迟
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    // 初始化日志记录器
    env_logger::init();

    info!("🚀 启动 Redis 订阅者...");

    // 创建并启动订阅者
    let subscriber = RedisSubscriber::new().await?;
    subscriber.start_subscribing().await?;

    Ok(())
}