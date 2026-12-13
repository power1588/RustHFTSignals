use hft_data_processor::data::market::MarketData;
use hft_data_processor::factors::{
    FactorCalculator,
    CorrectedOFICalculator, 
    VPINCalculator, 
    PriceImpactCalculator, 
    LiquidityCalculator,
    ToxicityLevel,
    LiquidityLevel
};
use hft_data_processor::infrastructure::logging;
use hft_data_processor::config::LoggingConfig;

use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};
use futures_util::StreamExt;
use serde_json::Value;
use tokio::time::{sleep, Duration, Instant};
use chrono::{DateTime, Utc};
use tracing::{info, warn, error, debug};
use std::collections::HashMap;

/// Binance实时高频因子计算系统
pub struct BinanceRealtimeFactors {
    /// 交易对
    symbol: String,
    /// 修正版OFI计算器
    ofi_calculator: CorrectedOFICalculator,
    /// VPIN计算器
    vpin_calculator: VPINCalculator,
    /// 价格冲击计算器
    price_impact_calculator: PriceImpactCalculator,
    /// 流动性计算器
    liquidity_calculator: LiquidityCalculator,
    /// 统计信息
    stats: RealtimeStats,
    /// 上次输出时间
    last_output: Option<Instant>,
    /// 输出间隔(秒)
    output_interval: u64,
}

/// 实时统计信息
#[derive(Debug, Default)]
pub struct RealtimeStats {
    /// 总交易笔数
    pub total_trades: u64,
    /// 开始时间
    pub start_time: Option<Instant>,
    /// 最新价格
    pub latest_price: Option<f64>,
    /// 最新成交量
    pub latest_volume: Option<f64>,
    /// 因子计算次数
    pub factor_calculations: HashMap<String, u64>,
}

impl RealtimeStats {
    /// 更新统计信息
    pub fn update(&mut self, market_data: &MarketData) {
        self.total_trades += 1;
        if self.start_time.is_none() {
            self.start_time = Some(Instant::now());
        }
        self.latest_price = market_data.price;
        self.latest_volume = market_data.quantity;
    }

    /// 增加因子计算次数
    pub fn increment_factor(&mut self, factor_name: &str) {
        *self.factor_calculations.entry(factor_name.to_string()).or_insert(0) += 1;
    }

    /// 获取运行时长
    pub fn runtime_duration(&self) -> Duration {
        self.start_time.map(|t| t.elapsed()).unwrap_or_default()
    }

    /// 获取交易频率(笔/秒)
    pub fn trade_frequency(&self) -> f64 {
        let duration_secs = self.runtime_duration().as_secs_f64();
        if duration_secs > 0.0 {
            self.total_trades as f64 / duration_secs
        } else {
            0.0
        }
    }
}

impl BinanceRealtimeFactors {
    /// 创建新的实时因子计算系统
    pub fn new(symbol: String, output_interval: u64) -> Self {
        // 优化后的VPIN配置 - 增加桶容量，提高统计稳定性
        let vpin_config = hft_data_processor::factors::vpin::DynamicBucketConfig {
            history_window_hours: 1,      // 1小时历史窗口
            bucket_interval_seconds: 10,  // 增加到10秒间隔
            min_bucket_volume: 0.05,      // 增加最小桶容量到0.05 BTC
            max_bucket_volume: 2.0,       // 增加最大桶容量到2.0 BTC
            update_frequency_seconds: 60, // 每分钟更新一次
        };

        Self {
            symbol,
            ofi_calculator: CorrectedOFICalculator::new(5000, 10), // 5秒窗口，10笔最小交易
            vpin_calculator: VPINCalculator::new(
                vpin_config,
                25, // 减少到25个桶，只需13个桶就能开始计算
                hft_data_processor::factors::vpin::TradeClassificationMethod::TradeDirection
            ),
            price_impact_calculator: PriceImpactCalculator::with_defaults(),
            liquidity_calculator: LiquidityCalculator::with_defaults(),
            stats: RealtimeStats::default(),
            last_output: None,
            output_interval,
        }
    }

    /// 处理交易数据
    pub async fn process_trade(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        // 解析Binance交易数据
        let market_data = self.parse_binance_trade(trade_data)?;
        
        // 更新统计信息
        self.stats.update(&market_data);

        // 计算各种因子
        let mut factor_results = HashMap::new();

        // 计算修正版OFI
        if let Ok(Some(ofi_factor)) = self.ofi_calculator.calculate(&market_data).await {
            factor_results.insert("ofi".to_string(), ofi_factor.value);
            self.stats.increment_factor("ofi");
        }

        // 计算VPIN
        if let Ok(Some(vpin_factor)) = self.vpin_calculator.calculate(&market_data).await {
            factor_results.insert("vpin".to_string(), vpin_factor.value);
            self.stats.increment_factor("vpin");
        }

        // 计算价格冲击
        if let Ok(Some(impact_factor)) = self.price_impact_calculator.calculate(&market_data).await {
            factor_results.insert("price_impact".to_string(), impact_factor.value);
            self.stats.increment_factor("price_impact");
        }

        // 计算流动性
        if let Ok(Some(liquidity_factor)) = self.liquidity_calculator.calculate(&market_data).await {
            factor_results.insert("liquidity".to_string(), liquidity_factor.value);
            self.stats.increment_factor("liquidity");
        }

        // 输出结果
        if self.should_output() {
            self.output_factors(&market_data, &factor_results).await;
            self.last_output = Some(Instant::now());
        }

        Ok(())
    }

    /// 判断是否应该输出
    fn should_output(&self) -> bool {
        match self.last_output {
            Some(last) => last.elapsed() >= Duration::from_secs(self.output_interval),
            None => true,
        }
    }

    /// 输出因子计算结果
    async fn output_factors(&self, market_data: &MarketData, factors: &HashMap<String, f64>) {
        let timestamp = market_data.timestamp.format("%Y-%m-%d %H:%M:%S%.3f");
        let price = market_data.price.unwrap_or(0.0);
        let volume = market_data.quantity.unwrap_or(0.0);

        // 清屏并输出标题
        print!("\x1B[2J\x1B[1;1H"); // ANSI清屏命令
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                    🚀 Binance BTC 实时高频因子监控系统                        ║");
        println!("╠══════════════════════════════════════════════════════════════════════════════╣");
        println!("║ 时间: {}                                              ║", timestamp);
        println!("║ 交易对: {}                                                              ║", self.symbol);
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();

        // 市场基础信息
        println!("📊 市场数据:");
        println!("   💰 当前价格: ${:.2}", price);
        println!("   📈 成交量: {:.6} BTC", volume);
        println!("   💵 成交额: ${:.2}", price * volume);
        println!();

        // 系统统计
        let runtime = self.stats.runtime_duration();
        println!("⚡ 系统统计:");
        println!("   🕐 运行时长: {:02}:{:02}:{:02}", 
                 runtime.as_secs() / 3600, 
                 (runtime.as_secs() % 3600) / 60, 
                 runtime.as_secs() % 60);
        println!("   📊 总交易笔数: {}", self.stats.total_trades);
        println!("   🔄 交易频率: {:.2} 笔/秒", self.stats.trade_frequency());
        println!();

        // 高频因子结果
        println!("🔬 高频因子分析:");
        
        // OFI因子
        if let Some(&ofi_value) = factors.get("ofi") {
            let ofi_signal = if ofi_value > 100.0 {
                "🟢 强买入压力"
            } else if ofi_value > 0.0 {
                "🟡 买入压力"
            } else if ofi_value > -100.0 {
                "🟡 卖出压力"
            } else {
                "🔴 强卖出压力"
            };
            
            let ofi_stats = self.ofi_calculator.get_statistics();
            println!("   📊 修正版OFI: {:.6} | 信号: {} | 快照数: {}", 
                     ofi_value, ofi_signal, ofi_stats.snapshot_count);
        } else {
            println!("   📊 修正版OFI: 计算中... (需要更多数据)");
        }

        // VPIN因子
        if let Some(&vpin_value) = factors.get("vpin") {
            let vpin_stats = self.vpin_calculator.get_statistics();
            let toxicity_level = vpin_stats.toxicity_level.unwrap_or(ToxicityLevel::VeryLow);
            let toxicity_emoji = match toxicity_level {
                ToxicityLevel::VeryLow => "✅",
                ToxicityLevel::Low => "🟡",
                ToxicityLevel::Medium => "🟠",
                ToxicityLevel::High => "🔴",
            };
            
            // 添加VPIN值的详细解释
            let vpin_interpretation = if vpin_value > 0.8 {
                "极高毒性 - 市场存在严重不平衡"
            } else if vpin_value > 0.6 {
                "中等毒性 - 市场活跃度较高"
            } else if vpin_value > 0.4 {
                "低毒性 - 市场相对正常"
            } else {
                "极低毒性 - 市场非常健康"
            };
            
            println!("   🧪 VPIN毒性: {:.4} | 等级: {} {} | 桶数: {} | {}", 
                     vpin_value, toxicity_emoji, toxicity_level.as_str(), 
                     vpin_stats.bucket_count, vpin_interpretation);
        } else {
            println!("   🧪 VPIN毒性: 积累中... (需要更多成交量数据)");
        }

        // 价格冲击
        if let Some(&impact_value) = factors.get("price_impact") {
            let impact_stats = self.price_impact_calculator.get_statistics();
            let impact_level = if impact_value.abs() > 50.0 {
                "🔥 高冲击"
            } else if impact_value.abs() > 20.0 {
                "⚡ 中冲击"
            } else {
                "💧 低冲击"
            };
            
            println!("   ⚡ 价格冲击: {:.2} bps | 级别: {} | 交易数: {}", 
                     impact_value, impact_level, impact_stats.trade_count);
        } else {
            println!("   ⚡ 价格冲击: 分析中... (需要更多交易历史)");
        }

        // 流动性指标
        if let Some(&liquidity_value) = factors.get("liquidity") {
            let liquidity_stats = self.liquidity_calculator.get_statistics();
            if let Some(ref metrics) = liquidity_stats.current_metrics {
                let liquidity_emoji = match metrics.liquidity_level {
                    LiquidityLevel::VeryHigh => "🌊🌊🌊",
                    LiquidityLevel::High => "🌊🌊",
                    LiquidityLevel::Medium => "🌊",
                    LiquidityLevel::Low => "🏜️",
                    LiquidityLevel::VeryLow => "🏜️🏜️",
                };
                
                println!("   💧 Amihud非流动性: {:.2} | 等级: {} {} | 有效价差: {:.2} bps", 
                         liquidity_value, liquidity_emoji, metrics.liquidity_level.as_str(), 
                         metrics.effective_spread_bps);
            } else {
                println!("   💧 流动性: {:.2} | 状态: 计算中...", liquidity_value);
            }
        } else {
            println!("   💧 流动性: 评估中... (需要更多价格数据)");
        }

        println!();

        // 因子计算统计
        println!("📈 因子计算统计:");
        for (factor_name, count) in &self.stats.factor_calculations {
            let success_rate = (*count as f64 / self.stats.total_trades as f64) * 100.0;
            println!("   {} {}: {} 次 ({:.1}%)", 
                     match factor_name.as_str() {
                         "ofi" => "📊",
                         "vpin" => "🧪",
                         "price_impact" => "⚡",
                         "liquidity" => "💧",
                         _ => "📈",
                     },
                     factor_name.to_uppercase(), count, success_rate);
        }

        println!();
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("💡 提示: 按 Ctrl+C 停止监控");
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

    /// 连接到Binance WebSocket并开始监控
    pub async fn start_monitoring(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let symbol_lower = self.symbol.to_lowercase();
        let ws_base = std::env::var("BINANCE_WS_BASE")
            .unwrap_or_else(|_| "wss://data-stream.binance.vision".to_string());
        let ws_url = format!("{}/ws/{}@trade", ws_base, symbol_lower);
        
        info!("🔗 连接到Binance WebSocket: {}", ws_url);
        info!("📊 开始监控 {} 的实时高频因子...", self.symbol);
        
        // 显示初始界面
        self.show_startup_info();
        
        loop {
            match self.connect_and_process(&ws_url).await {
                Ok(_) => {
                    warn!("WebSocket连接正常关闭，准备重连...");
                }
                Err(e) => {
                    error!("WebSocket连接错误: {}，5秒后重连...", e);
                    sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    /// 显示启动信息
    fn show_startup_info(&self) {
        print!("\x1B[2J\x1B[1;1H"); // 清屏
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                    🚀 Binance BTC 实时高频因子监控系统                        ║");
        println!("╠══════════════════════════════════════════════════════════════════════════════╣");
        println!("║                                  🔄 正在启动...                               ║");
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();
        println!("📊 监控配置:");
        println!("   🎯 交易对: {}", self.symbol);
        println!("   ⏱️  输出间隔: {} 秒", self.output_interval);
        println!("   🔬 监控因子:");
        println!("      📊 修正版OFI (订单流不平衡)");
        println!("      🧪 VPIN (知情交易概率)");
        println!("      ⚡ 价格冲击分析");
        println!("      💧 流动性度量");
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
                Message::Ping(_) => {
                    debug!("收到Ping");
                }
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

    // 创建实时因子监控系统
    let mut monitor = BinanceRealtimeFactors::new(
        "BTCUSDT".to_string(),  // 监控BTC/USDT
        2,                      // 每2秒输出一次结果
    );
    
    // 开始监控
    monitor.start_monitoring().await?;

    Ok(())
}