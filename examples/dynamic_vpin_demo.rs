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

/// 动态VPIN演示系统
pub struct DynamicVPINDemo {
    /// 交易对
    symbol: String,
    /// 动态VPIN计算器
    vpin_calculator: VPINCalculator,
    /// 统计信息
    stats: DemoStats,
    /// 上次输出时间
    last_output: Option<Instant>,
}

/// 演示统计信息
#[derive(Debug, Default)]
pub struct DemoStats {
    /// 总交易笔数
    pub total_trades: u64,
    /// VPIN计算次数
    pub vpin_calculations: u64,
    /// 开始时间
    pub start_time: Option<Instant>,
}

impl DynamicVPINDemo {
    /// 创建新的动态VPIN演示系统
    pub fn new(symbol: String) -> Self {
        // 配置动态桶参数
        let bucket_config = DynamicBucketConfig {
            history_window_hours: 1,      // 1小时历史窗口
            bucket_interval_seconds: 5,   // 5秒间隔
            min_bucket_volume: 1.0,       // 最小桶容量
            max_bucket_volume: 1000.0,    // 最大桶容量
            update_frequency_seconds: 30, // 每30秒更新一次
        };

        Self {
            symbol,
            vpin_calculator: VPINCalculator::new(
                bucket_config,
                30, // 使用30个桶
                hft_data_processor::factors::vpin::TradeClassificationMethod::TradeDirection
            ),
            stats: DemoStats::default(),
            last_output: None,
        }
    }

    /// 处理交易数据
    pub async fn process_trade(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        let market_data = self.parse_binance_trade(trade_data)?;
        
        // 更新统计信息
        self.stats.total_trades += 1;
        if self.stats.start_time.is_none() {
            self.stats.start_time = Some(Instant::now());
        }

        // 计算VPIN
        if let Ok(Some(_vpin_factor)) = self.vpin_calculator.calculate(&market_data).await {
            self.stats.vpin_calculations += 1;
        }

        // 输出结果
        if self.should_output() {
            self.output_vpin_analysis(&market_data).await;
            self.last_output = Some(Instant::now());
        }

        Ok(())
    }

    /// 判断是否应该输出
    fn should_output(&self) -> bool {
        match self.last_output {
            Some(last) => last.elapsed() >= Duration::from_secs(3),
            None => true,
        }
    }

    /// 输出VPIN分析结果
    async fn output_vpin_analysis(&self, market_data: &MarketData) {
        let timestamp = market_data.timestamp.format("%H:%M:%S");
        let price = market_data.price.unwrap_or(0.0);
        let volume = market_data.quantity.unwrap_or(0.0);

        // 清屏并输出标题
        print!("\x1B[2J\x1B[1;1H");
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                    🧪 动态VPIN计算演示系统                                    ║");
        println!("╠══════════════════════════════════════════════════════════════════════════════╣");
        println!("║ 时间: {}                                                              ║", timestamp);
        println!("║ 交易对: {}                                                              ║", self.symbol);
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();

        // 当前交易信息
        println!("📊 当前交易:");
        println!("   💰 价格: ${:.2}", price);
        println!("   📈 成交量: {:.6} BTC", volume);
        println!();

        // 系统统计
        let runtime = self.stats.start_time.map(|t| t.elapsed()).unwrap_or_default();
        println!("⚡ 系统统计:");
        println!("   🕐 运行时长: {:02}:{:02}:{:02}", 
                 runtime.as_secs() / 3600, 
                 (runtime.as_secs() % 3600) / 60, 
                 runtime.as_secs() % 60);
        println!("   📊 总交易: {}", self.stats.total_trades);
        println!("   🧪 VPIN计算: {} 次", self.stats.vpin_calculations);
        println!();

        // 动态桶配置
        let config = self.vpin_calculator.get_bucket_config();
        println!("⚙️ 动态桶配置:");
        println!("   📅 历史窗口: {} 小时", config.history_window_hours);
        println!("   ⏱️ 桶间隔: {} 秒", config.bucket_interval_seconds);
        println!("   📏 桶容量范围: {:.1} - {:.1}", config.min_bucket_volume, config.max_bucket_volume);
        println!("   🔄 更新频率: {} 秒", config.update_frequency_seconds);
        println!();

        // VPIN统计信息
        let vpin_stats = self.vpin_calculator.get_statistics();
        println!("🧪 VPIN分析:");
        
        if let Some(vpin_value) = vpin_stats.current_vpin {
            let toxicity_emoji = match vpin_stats.toxicity_level {
                Some(level) => match level {
                    hft_data_processor::factors::ToxicityLevel::VeryLow => "✅",
                    hft_data_processor::factors::ToxicityLevel::Low => "🟢",
                    hft_data_processor::factors::ToxicityLevel::Medium => "🟡",
                    hft_data_processor::factors::ToxicityLevel::High => "🔴",
                },
                None => "❓",
            };
            
            let toxicity_name = vpin_stats.toxicity_level
                .map(|level| level.as_str())
                .unwrap_or("Unknown");
            
            println!("   📊 VPIN值: {:.4}", vpin_value);
            println!("   🎯 毒性等级: {} {}", toxicity_emoji, toxicity_name);
        } else {
            println!("   📊 VPIN值: 计算中... (需要更多数据)");
        }

        println!("   🪣 完整桶数: {}", vpin_stats.bucket_count);
        println!("   📦 当前桶填充: {:.1}%", vpin_stats.current_bucket_fill * 100.0);
        println!("   📏 当前桶容量: {:.2}", vpin_stats.current_bucket_volume);
        println!("   📈 平均桶容量: {:.2}", vpin_stats.avg_bucket_volume);
        println!("   ⚖️ 平均不平衡: {:.4}", vpin_stats.avg_imbalance);
        println!("   ⏱️ 平均桶时长: {:.1} 秒", vpin_stats.avg_bucket_duration_ms / 1000.0);
        println!("   📚 历史数据点: {}", vpin_stats.volume_history_count);
        println!();

        // 动态调整说明
        println!("💡 动态调整原理:");
        println!("   1️⃣ 收集最近{}小时的成交量数据", config.history_window_hours);
        println!("   2️⃣ 计算每小时平均成交量");
        println!("   3️⃣ 按{}秒间隔计算目标桶容量", config.bucket_interval_seconds);
        println!("   4️⃣ 应用最小/最大限制: {:.1}-{:.1}", config.min_bucket_volume, config.max_bucket_volume);
        println!("   5️⃣ 每{}秒更新一次桶容量", config.update_frequency_seconds);
        println!();

        // 优势说明
        println!("🚀 动态VPIN优势:");
        println!("   ✅ 自适应市场活跃度变化");
        println!("   ✅ 减少数据积累等待时间");
        println!("   ✅ 基于历史数据的智能调整");
        println!("   ✅ 更快的因子生成速度");
        println!();

        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("💡 提示: 按 Ctrl+C 停止演示");
        println!();
    }

    /// 解析Binance交易数据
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

    /// 开始监控
    pub async fn start_monitoring(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let symbol_lower = self.symbol.to_lowercase();
        let ws_url = format!("wss://stream.binance.com:9443/ws/{}@trade", symbol_lower);
        
        info!("🔗 连接到Binance WebSocket: {}", ws_url);
        info!("🧪 开始动态VPIN演示: {}", self.symbol);
        
        self.show_startup_info();
        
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

    /// 显示启动信息
    fn show_startup_info(&self) {
        print!("\x1B[2J\x1B[1;1H");
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                    🧪 动态VPIN计算演示系统                                    ║");
        println!("╠══════════════════════════════════════════════════════════════════════════════╣");
        println!("║                                  🔄 正在启动...                               ║");
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();
        println!("🎯 演示目标:");
        println!("   展示基于历史成交量的动态VPIN桶容量计算");
        println!("   对比传统固定桶容量的优势");
        println!();
        println!("📊 监控配置:");
        println!("   🎯 交易对: {}", self.symbol);
        println!("   🧪 因子: 动态VPIN (Volume-Synchronized Probability of Informed Trading)");
        println!();
        println!("🔗 正在连接到Binance WebSocket...");
        println!();
    }

    /// 连接WebSocket并处理消息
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
    // 初始化日志系统
    let logging_config = LoggingConfig {
        log_level: "info".to_string(),
        log_file: None,
        json_format: false,
    };
    logging::init_logging(&logging_config)?;

    // 创建动态VPIN演示系统
    let mut demo = DynamicVPINDemo::new("BTCUSDT".to_string());
    
    // 开始演示
    demo.start_monitoring().await?;

    Ok(())
}