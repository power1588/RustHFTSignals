use hft_data_processor::factors::{VPINCalculator, FactorCalculator};
use hft_data_processor::data::market::MarketData;
use hft_data_processor::infrastructure::logging;
use hft_data_processor::config::LoggingConfig;

use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};
use futures_util::StreamExt;
use serde_json::Value;
use tokio::time::{sleep, Duration, Instant};
use chrono::{DateTime, Utc};
use tracing::{info, warn, error};

/// VPIN调试系统
pub struct VPINDebugMonitor {
    /// 交易对
    symbol: String,
    /// VPIN计算器
    vpin_calculator: VPINCalculator,
    /// 统计信息
    total_trades: u64,
    start_time: Option<Instant>,
    last_debug_output: Option<Instant>,
}

impl VPINDebugMonitor {
    pub fn new(symbol: String) -> Self {
        Self {
            symbol,
            vpin_calculator: VPINCalculator::with_defaults(),
            total_trades: 0,
            start_time: None,
            last_debug_output: None,
        }
    }

    /// 处理交易数据并输出调试信息
    pub async fn process_trade(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        let market_data = self.parse_binance_trade(trade_data)?;
        
        self.total_trades += 1;
        if self.start_time.is_none() {
            self.start_time = Some(Instant::now());
        }

        // 尝试计算VPIN
        let _result = self.vpin_calculator.calculate(&market_data).await;

        // 每5秒输出一次详细的调试信息
        if self.should_debug_output() {
            self.output_debug_info().await;
            self.last_debug_output = Some(Instant::now());
        }

        Ok(())
    }

    fn should_debug_output(&self) -> bool {
        match self.last_debug_output {
            Some(last) => last.elapsed() >= Duration::from_secs(5),
            None => true,
        }
    }

    async fn output_debug_info(&self) {
        let stats = self.vpin_calculator.get_statistics();
        let config = self.vpin_calculator.get_bucket_config();
        let runtime = self.start_time.map(|t| t.elapsed()).unwrap_or_default();

        print!("\x1B[2J\x1B[1;1H"); // 清屏
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                          🔍 VPIN 调试监控系统                                ║");
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();

        println!("⏱️ 运行状态:");
        println!("   🕐 运行时长: {:02}:{:02}:{:02}", 
                 runtime.as_secs() / 3600, 
                 (runtime.as_secs() % 3600) / 60, 
                 runtime.as_secs() % 60);
        println!("   📊 总交易数: {}", self.total_trades);
        println!("   🔄 交易频率: {:.2} 笔/秒", 
                 self.total_trades as f64 / runtime.as_secs_f64().max(1.0));
        println!();

        println!("⚙️ VPIN配置:");
        println!("   📅 历史窗口: {} 小时", config.history_window_hours);
        println!("   ⏱️ 桶间隔: {} 秒", config.bucket_interval_seconds);
        println!("   📏 桶容量范围: {:.1} - {:.1}", config.min_bucket_volume, config.max_bucket_volume);
        println!("   🔄 更新频率: {} 秒", config.update_frequency_seconds);
        println!("   🎯 目标桶数: 50 (需要25个桶开始计算)");
        println!();

        println!("📊 VPIN状态:");
        println!("   🪣 完整桶数: {} / 25 (需要)", stats.bucket_count);
        println!("   📦 当前桶填充: {:.1}%", stats.current_bucket_fill * 100.0);
        println!("   📏 当前桶容量: {:.2}", stats.current_bucket_volume);
        println!("   📈 平均桶容量: {:.2}", stats.avg_bucket_volume);
        println!("   📚 历史数据点: {}", stats.volume_history_count);
        println!();

        if let Some(vpin_value) = stats.current_vpin {
            println!("✅ VPIN计算结果:");
            println!("   🧪 VPIN值: {:.4}", vpin_value);
            if let Some(toxicity) = stats.toxicity_level {
                println!("   🎯 毒性等级: {}", toxicity.as_str());
            }
        } else {
            println!("❌ VPIN计算状态:");
            println!("   📊 状态: 积累中...");
            println!("   🎯 进度: {:.1}% ({}/25)", 
                     (stats.bucket_count as f64 / 25.0) * 100.0, 
                     stats.bucket_count);
            
            let remaining = 25 - stats.bucket_count;
            if remaining > 0 {
                println!("   ⏳ 还需要: {} 个完整桶", remaining);
                
                // 估算剩余时间
                if stats.bucket_count > 0 {
                    let avg_bucket_time = runtime.as_secs_f64() / stats.bucket_count as f64;
                    let estimated_remaining_time = avg_bucket_time * remaining as f64;
                    println!("   ⏰ 预计还需: {:.1} 秒", estimated_remaining_time);
                }
            }
        }
        
        println!();
        println!("🔍 调试信息:");
        println!("   ⚖️ 平均不平衡: {:.4}", stats.avg_imbalance);
        println!("   ⏱️ 平均桶时长: {:.1} 秒", stats.avg_bucket_duration_ms / 1000.0);
        
        // 检查潜在问题
        println!();
        println!("🚨 问题诊断:");
        
        if stats.volume_history_count < 10 {
            println!("   ⚠️ 历史数据不足: {} < 10", stats.volume_history_count);
        } else {
            println!("   ✅ 历史数据充足: {}", stats.volume_history_count);
        }
        
        if stats.current_bucket_volume < config.min_bucket_volume * 1.1 {
            println!("   ⚠️ 桶容量可能过小: {:.2}", stats.current_bucket_volume);
        } else {
            println!("   ✅ 桶容量正常: {:.2}", stats.current_bucket_volume);
        }
        
        if stats.current_bucket_fill < 0.1 {
            println!("   ⚠️ 当前桶填充过慢: {:.1}%", stats.current_bucket_fill * 100.0);
        } else {
            println!("   ✅ 当前桶填充正常: {:.1}%", stats.current_bucket_fill * 100.0);
        }

        println!();
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("💡 提示: 按 Ctrl+C 停止调试");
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
        info!("🔍 开始VPIN调试监控: {}", self.symbol);
        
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

    let mut monitor = VPINDebugMonitor::new("BTCUSDT".to_string());
    monitor.start_monitoring().await?;

    Ok(())
}