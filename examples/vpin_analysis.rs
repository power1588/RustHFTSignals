use hft_data_processor::factors::{VPINCalculator, FactorCalculator};
use hft_data_processor::factors::vpin::DynamicBucketConfig;
use hft_data_processor::data::market::MarketData;
use hft_data_processor::infrastructure::logging;
use hft_data_processor::config::LoggingConfig;

use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};
use futures_util::StreamExt;
use serde_json::Value;
use tokio::time::{sleep, Duration, Instant};
use chrono::{DateTime, Utc};
use tracing::{info, warn, error};
use std::collections::VecDeque;

/// VPIN详细分析系统
pub struct VPINAnalysisMonitor {
    /// 交易对
    symbol: String,
    /// VPIN计算器
    vpin_calculator: VPINCalculator,
    /// 统计信息
    total_trades: u64,
    start_time: Option<Instant>,
    last_analysis_output: Option<Instant>,
    /// 交易分类统计
    buy_trades: u64,
    sell_trades: u64,
    /// 最近的交易记录
    recent_trades: VecDeque<TradeAnalysis>,
}

#[derive(Debug, Clone)]
struct TradeAnalysis {
    timestamp: DateTime<Utc>,
    price: f64,
    volume: f64,
    is_buy: bool,
    is_buyer_maker: bool,
}

impl VPINAnalysisMonitor {
    pub fn new(symbol: String) -> Self {
        // 使用更保守的VPIN配置进行分析
        let vpin_config = DynamicBucketConfig {
            history_window_hours: 1,
            bucket_interval_seconds: 5,
            min_bucket_volume: 0.01,  // 0.01 BTC
            max_bucket_volume: 1.0,   // 1.0 BTC (更小的范围)
            update_frequency_seconds: 30,
        };

        Self {
            symbol,
            vpin_calculator: VPINCalculator::new(
                vpin_config,
                20, // 20个桶，10个桶开始计算
                hft_data_processor::factors::vpin::TradeClassificationMethod::TradeDirection
            ),
            total_trades: 0,
            start_time: None,
            last_analysis_output: None,
            buy_trades: 0,
            sell_trades: 0,
            recent_trades: VecDeque::with_capacity(100),
        }
    }

    /// 处理交易数据并进行详细分析
    pub async fn process_trade(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        let market_data = self.parse_binance_trade(trade_data)?;
        
        // 分析交易分类
        let is_buyer_maker = market_data.is_buyer_maker.unwrap_or(false);
        let is_buy = !is_buyer_maker; // Binance逻辑：!is_buyer_maker = 买方主动
        
        // 记录交易分析
        let trade_analysis = TradeAnalysis {
            timestamp: market_data.timestamp,
            price: market_data.price.unwrap_or(0.0),
            volume: market_data.quantity.unwrap_or(0.0),
            is_buy,
            is_buyer_maker,
        };
        
        self.recent_trades.push_back(trade_analysis);
        if self.recent_trades.len() > 100 {
            self.recent_trades.pop_front();
        }

        self.total_trades += 1;
        if self.start_time.is_none() {
            self.start_time = Some(Instant::now());
        }

        // 统计买卖分类
        if is_buy {
            self.buy_trades += 1;
        } else {
            self.sell_trades += 1;
        }

        // 计算VPIN
        let _result = self.vpin_calculator.calculate(&market_data).await;

        // 每10秒输出一次详细分析
        if self.should_analysis_output() {
            self.output_detailed_analysis().await;
            self.last_analysis_output = Some(Instant::now());
        }

        Ok(())
    }

    fn should_analysis_output(&self) -> bool {
        match self.last_analysis_output {
            Some(last) => last.elapsed() >= Duration::from_secs(10),
            None => true,
        }
    }

    async fn output_detailed_analysis(&self) {
        let stats = self.vpin_calculator.get_statistics();
        let config = self.vpin_calculator.get_bucket_config();
        let runtime = self.start_time.map(|t| t.elapsed()).unwrap_or_default();

        print!("\x1B[2J\x1B[1;1H"); // 清屏
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                        🔬 VPIN 详细分析系统                                   ║");
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();

        // 基础统计
        println!("📊 基础统计:");
        println!("   🕐 运行时长: {:02}:{:02}:{:02}", 
                 runtime.as_secs() / 3600, 
                 (runtime.as_secs() % 3600) / 60, 
                 runtime.as_secs() % 60);
        println!("   📈 总交易数: {}", self.total_trades);
        println!("   🔄 交易频率: {:.2} 笔/秒", 
                 self.total_trades as f64 / runtime.as_secs_f64().max(1.0));
        println!();

        // 交易分类分析
        let buy_ratio = if self.total_trades > 0 {
            self.buy_trades as f64 / self.total_trades as f64
        } else {
            0.0
        };
        
        println!("🎯 交易分类分析:");
        println!("   🟢 买方主动: {} 笔 ({:.1}%)", self.buy_trades, buy_ratio * 100.0);
        println!("   🔴 卖方主动: {} 笔 ({:.1}%)", self.sell_trades, (1.0 - buy_ratio) * 100.0);
        println!("   ⚖️ 买卖比例: {:.3}", buy_ratio);
        
        // 分析买卖不平衡程度
        let imbalance_severity = if buy_ratio > 0.7 {
            "🔥 严重买入倾斜"
        } else if buy_ratio > 0.6 {
            "🟡 中度买入倾斜"
        } else if buy_ratio > 0.4 {
            "✅ 相对平衡"
        } else if buy_ratio > 0.3 {
            "🟡 中度卖出倾斜"
        } else {
            "🔥 严重卖出倾斜"
        };
        println!("   📊 不平衡程度: {}", imbalance_severity);
        println!();

        // VPIN配置
        println!("⚙️ VPIN配置:");
        println!("   📏 桶容量范围: {:.3} - {:.1} BTC", config.min_bucket_volume, config.max_bucket_volume);
        println!("   🎯 目标桶数: 20 (需要10个桶开始计算)");
        println!("   ⏱️ 桶间隔: {} 秒", config.bucket_interval_seconds);
        println!();

        // VPIN状态详细分析
        println!("🧪 VPIN状态详细分析:");
        println!("   🪣 完整桶数: {} / 10 (需要)", stats.bucket_count);
        println!("   📦 当前桶填充: {:.1}%", stats.current_bucket_fill * 100.0);
        println!("   📏 当前桶容量: {:.3} BTC", stats.current_bucket_volume);
        println!("   📈 平均桶容量: {:.3} BTC", stats.avg_bucket_volume);
        println!("   📚 历史数据点: {}", stats.volume_history_count);
        
        if let Some(vpin_value) = stats.current_vpin {
            println!("   ✅ VPIN值: {:.4}", vpin_value);
            if let Some(toxicity) = stats.toxicity_level {
                println!("   🎯 毒性等级: {}", toxicity.as_str());
            }
            
            // VPIN值分析
            println!();
            println!("🔍 VPIN值分析:");
            println!("   📊 理论范围: 0.0 - 1.0");
            println!("   📈 当前值: {:.4}", vpin_value);
            
            if vpin_value > 0.8 {
                println!("   ⚠️ 异常高值: 可能存在计算问题或市场极端情况");
            } else if vpin_value > 0.5 {
                println!("   🔴 高毒性: 市场存在大量知情交易");
            } else if vpin_value > 0.3 {
                println!("   🟡 中毒性: 市场活跃度较高");
            } else {
                println!("   ✅ 正常范围: 市场相对健康");
            }
        } else {
            println!("   ❌ VPIN值: 计算中...");
            let progress = (stats.bucket_count as f64 / 10.0) * 100.0;
            println!("   🎯 进度: {:.1}% ({}/10)", progress, stats.bucket_count);
        }
        
        println!();
        
        // 最近交易样本分析
        if !self.recent_trades.is_empty() {
            println!("📋 最近10笔交易样本:");
            let sample_size = self.recent_trades.len().min(10);
            let recent_sample: Vec<_> = self.recent_trades.iter().rev().take(sample_size).collect();
            
            for (i, trade) in recent_sample.iter().enumerate() {
                let direction = if trade.is_buy { "🟢买" } else { "🔴卖" };
                println!("   {}. {} ${:.2} {:.4}BTC {}", 
                         i + 1, 
                         direction, 
                         trade.price, 
                         trade.volume,
                         trade.timestamp.format("%H:%M:%S"));
            }
            
            // 样本统计
            let sample_buy_count = recent_sample.iter().filter(|t| t.is_buy).count();
            let sample_buy_ratio = sample_buy_count as f64 / sample_size as f64;
            println!("   📊 样本买入比例: {:.1}% ({}/{})", 
                     sample_buy_ratio * 100.0, sample_buy_count, sample_size);
        }

        println!();
        println!("🚨 潜在问题诊断:");
        
        // 诊断VPIN偏高的可能原因
        if let Some(vpin_value) = stats.current_vpin {
            if vpin_value > 0.8 {
                println!("   ⚠️ VPIN值异常高 (>{:.1})", 0.8);
                println!("      可能原因:");
                println!("      1. 桶容量设置过小，导致每个桶内交易数量少");
                println!("      2. 市场确实存在极端的买卖不平衡");
                println!("      3. 交易分类算法可能存在偏差");
            }
        }
        
        if buy_ratio > 0.8 || buy_ratio < 0.2 {
            println!("   ⚠️ 交易分类严重不平衡 ({:.1}%)", buy_ratio * 100.0);
            println!("      建议检查交易分类逻辑");
        }
        
        if stats.current_bucket_volume < 0.05 {
            println!("   ⚠️ 桶容量可能过小 ({:.3} BTC)", stats.current_bucket_volume);
            println!("      建议增加最小桶容量");
        }

        println!();
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("💡 提示: 按 Ctrl+C 停止分析");
        println!();
    }

    fn parse_binance_trade(&self, data: &Value) -> Result<MarketData, Box<dyn std::error::Error>> {
        let symbol = data["s"].as_str().unwrap_or("UNKNOWN").to_string();
        let trade_id = data["t"].as_u64().unwrap_or(0).to_string();
        let price = data["p"].as_str().unwrap_or("0").parse::<f64>()?;
        let quantity = data["q"].as_str().unwrap_or("0").parse::<f64>()?;
        let is_buyer_maker = data["m"].as_bool().unwrap_or(false);
        let timestamp_ms = data["T"].as_u64().unwrap_or(0);
        
        let timestamp = DateTime::from_timestamp_millis(timestamp_ms as i64)
            .unwrap_or_else(|| Utc::now());

        Ok(MarketData::new_trade(
            symbol,
            "binance".to_string(),
            trade_id,
            price,
            quantity,
            is_buyer_maker,
            data["t"].as_u64().unwrap_or(0),
        ))
    }

    pub async fn start_monitoring(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let symbol_lower = self.symbol.to_lowercase();
        let ws_url = format!("wss://stream.binance.com:9443/ws/{}@trade", symbol_lower);
        
        info!("🔗 连接到Binance WebSocket: {}", ws_url);
        info!("🔬 开始VPIN详细分析: {}", self.symbol);
        
        loop {
            match self.connect_and_process(&ws_url).await {
                Ok(_) => warn!("WebSocket连接正常关闭，准备重连..."),
                Err(e) => {
                    error!("WebSocket连接错误: {}，5秒后重连...", e);
                    sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    async fn connect_and_process(&mut self, ws_url: &str) -> Result<(), Box<dyn std::error::Error>> {
        let (ws_stream, _) = connect_async(ws_url).await?;
        info!("✅ WebSocket连接成功！");
        
        let (mut _write, mut read) = ws_stream.split();
        
        while let Some(message) = read.next().await {
            match message? {
                Message::Text(text) => {
                    if let Ok(trade_data) = serde_json::from_str::<Value>(&text) {
                        if let Err(e) = self.process_trade(&trade_data).await {
                            warn!("处理交易数据失败: {}", e);
                        }
                    }
                }
                Message::Close(_) => {
                    info!("WebSocket连接关闭");
                    break;
                }
                Message::Ping(_) => {}
                _ => {}
            }
        }
        
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let logging_config = LoggingConfig {
        log_level: "info".to_string(),
        log_file: None,
        json_format: false,
    };
    logging::init_logging(&logging_config)?;

    let mut monitor = VPINAnalysisMonitor::new("BTCUSDT".to_string());
    monitor.start_monitoring().await?;

    Ok(())
}