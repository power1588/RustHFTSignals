use hft_data_processor::data::market::MarketData;
use hft_data_processor::factors::{FactorCalculator, ofi::OrderFlowImbalanceCalculator, zscore::{ZScoreCalculator, ZScoreConfig}};
use hft_data_processor::signals::generator::SignalGenerator;
use hft_data_processor::infrastructure::logging;
use hft_data_processor::config::LoggingConfig;

use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};
use futures_util::StreamExt;
use serde_json::Value;
use tokio::time::{sleep, Duration, Instant};
use chrono::{DateTime, Utc};
use tracing::{info, warn, error, debug};

/// 高频因子信号监控器
pub struct LiveSignalMonitor {
    /// 交易对
    symbol: String,
    /// OFI计算器
    ofi_calculator: OrderFlowImbalanceCalculator,
    /// Z-Score计算器
    zscore_calculator: ZScoreCalculator,
    /// 信号生成器
    signal_generator: SignalGenerator,
    /// 价格动量计算器
    price_momentum: PriceMomentumCalculator,
    /// 成交量分析器
    volume_analyzer: VolumeAnalyzer,
    /// 统计信息
    stats: SignalStats,
    /// 上次输出时间
    last_output: Option<Instant>,
}

/// 价格动量计算器
#[derive(Debug)]
pub struct PriceMomentumCalculator {
    prices: Vec<(DateTime<Utc>, f64)>,
    window_size: usize,
}

impl PriceMomentumCalculator {
    pub fn new(window_size: usize) -> Self {
        Self {
            prices: Vec::with_capacity(window_size + 10),
            window_size,
        }
    }

    pub fn add_price(&mut self, timestamp: DateTime<Utc>, price: f64) {
        self.prices.push((timestamp, price));
        
        // 保持窗口大小
        if self.prices.len() > self.window_size {
            self.prices.remove(0);
        }
    }

    pub fn calculate_momentum(&self, period_seconds: i64) -> Option<f64> {
        if self.prices.len() < 2 {
            return None;
        }

        let current_time = self.prices.last()?.0;
        let target_time = current_time - chrono::Duration::seconds(period_seconds);
        
        // 找到最接近目标时间的价格
        let mut best_match = None;
        let mut min_diff = i64::MAX;
        
        for (timestamp, price) in &self.prices {
            let diff = (timestamp.timestamp() - target_time.timestamp()).abs();
            if diff < min_diff {
                min_diff = diff;
                best_match = Some(*price);
            }
        }

        if let (Some(old_price), Some((_, current_price))) = (best_match, self.prices.last()) {
            Some((current_price - old_price) / old_price * 100.0) // 百分比变化
        } else {
            None
        }
    }
}

/// 成交量分析器
#[derive(Debug)]
pub struct VolumeAnalyzer {
    volumes: Vec<(DateTime<Utc>, f64)>,
    window_size: usize,
}

impl VolumeAnalyzer {
    pub fn new(window_size: usize) -> Self {
        Self {
            volumes: Vec::with_capacity(window_size + 10),
            window_size,
        }
    }

    pub fn add_volume(&mut self, timestamp: DateTime<Utc>, volume: f64) {
        self.volumes.push((timestamp, volume));
        
        if self.volumes.len() > self.window_size {
            self.volumes.remove(0);
        }
    }

    pub fn calculate_volume_ratio(&self) -> Option<f64> {
        if self.volumes.len() < 10 {
            return None;
        }

        let recent_volume = self.volumes.last()?.1;
        let avg_volume: f64 = self.volumes.iter().map(|(_, v)| v).sum::<f64>() / self.volumes.len() as f64;
        
        if avg_volume > 0.0 {
            Some(recent_volume / avg_volume)
        } else {
            None
        }
    }

    pub fn calculate_volume_trend(&self, period: usize) -> Option<f64> {
        if self.volumes.len() < period * 2 {
            return None;
        }

        let recent_avg = self.volumes.iter().rev().take(period)
            .map(|(_, v)| v).sum::<f64>() / period as f64;
        
        let older_avg = self.volumes.iter().rev().skip(period).take(period)
            .map(|(_, v)| v).sum::<f64>() / period as f64;

        if older_avg > 0.0 {
            Some((recent_avg - older_avg) / older_avg * 100.0)
        } else {
            None
        }
    }
}

/// 信号统计
#[derive(Debug, Default)]
pub struct SignalStats {
    pub total_trades: u64,
    pub total_signals: u64,
    pub buy_signals: u64,
    pub sell_signals: u64,
}

impl LiveSignalMonitor {
    pub fn new(symbol: String) -> Self {
        Self {
            symbol,
            ofi_calculator: OrderFlowImbalanceCalculator::new(5000, 10), // 5秒窗口，10笔阈值
            zscore_calculator: ZScoreCalculator::new(ZScoreConfig::default()),
            signal_generator: SignalGenerator::new(1.5, -1.5, 0.1, 1.0),
            price_momentum: PriceMomentumCalculator::new(1000),
            volume_analyzer: VolumeAnalyzer::new(1000),
            stats: SignalStats::default(),
            last_output: None,
        }
    }

    /// 处理交易数据并计算因子
    pub async fn process_trade(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        // 解析Binance交易数据
        let market_data = self.parse_binance_trade(trade_data)?;
        
        // 更新价格和成交量数据
        if let (Some(price), Some(volume)) = (market_data.price, market_data.quantity) {
            self.price_momentum.add_price(market_data.timestamp, price);
            self.volume_analyzer.add_volume(market_data.timestamp, volume);
        }

        // 计算OFI因子
        let ofi_signal = if let Ok(Some(ofi_factor)) = self.ofi_calculator.calculate(&market_data).await {
            // 计算Z-Score
            if let Ok(Some(zscore_result)) = self.zscore_calculator.calculate_zscore(&ofi_factor) {
                Some((ofi_factor.value, zscore_result.z_score))
            } else {
                Some((ofi_factor.value, 0.0))
            }
        } else {
            None
        };

        // 计算价格动量
        let momentum_1s = self.price_momentum.calculate_momentum(1);
        let momentum_5s = self.price_momentum.calculate_momentum(5);
        let momentum_10s = self.price_momentum.calculate_momentum(10);

        // 计算成交量指标
        let volume_ratio = self.volume_analyzer.calculate_volume_ratio();
        let volume_trend = self.volume_analyzer.calculate_volume_trend(10);

        // 更新统计
        self.stats.total_trades += 1;

        // 输出信号（每秒最多输出一次）
        if self.should_output_signal() {
            self.output_signals(
                &market_data,
                ofi_signal,
                momentum_1s,
                momentum_5s,
                momentum_10s,
                volume_ratio,
                volume_trend,
            ).await;
            self.last_output = Some(Instant::now());
        }

        Ok(())
    }

    /// 判断是否应该输出信号
    fn should_output_signal(&self) -> bool {
        match self.last_output {
            Some(last) => last.elapsed() >= Duration::from_secs(1),
            None => true,
        }
    }

    /// 输出信号到控制台
    async fn output_signals(
        &mut self,
        market_data: &MarketData,
        ofi_signal: Option<(f64, f64)>,
        momentum_1s: Option<f64>,
        momentum_5s: Option<f64>,
        momentum_10s: Option<f64>,
        volume_ratio: Option<f64>,
        volume_trend: Option<f64>,
    ) {
        let timestamp = market_data.timestamp.format("%H:%M:%S");
        let price = market_data.price.unwrap_or(0.0);
        let volume = market_data.quantity.unwrap_or(0.0);

        println!("\n🚀 === {} 高频因子信号 === {}", self.symbol, timestamp);
        println!("💰 当前价格: ${:.2} | 成交量: {:.4}", price, volume);
        
        // OFI信号
        if let Some((ofi_value, ofi_zscore)) = ofi_signal {
            let ofi_signal_str = if ofi_zscore > 1.5 {
                "🟢 买入"
            } else if ofi_zscore < -1.5 {
                "🔴 卖出"
            } else {
                "⚪ 中性"
            };
            println!("📊 OFI因子: {:.6} | Z-Score: {:.3} | 信号: {}", ofi_value, ofi_zscore, ofi_signal_str);
        } else {
            println!("📊 OFI因子: 计算中...");
        }

        // 价格动量信号
        println!("📈 价格动量:");
        if let Some(m1) = momentum_1s {
            let m1_signal = if m1 > 0.1 { "🟢" } else if m1 < -0.1 { "🔴" } else { "⚪" };
            println!("   1秒: {:.3}% {}", m1, m1_signal);
        }
        if let Some(m5) = momentum_5s {
            let m5_signal = if m5 > 0.2 { "🟢" } else if m5 < -0.2 { "🔴" } else { "⚪" };
            println!("   5秒: {:.3}% {}", m5, m5_signal);
        }
        if let Some(m10) = momentum_10s {
            let m10_signal = if m10 > 0.3 { "🟢" } else if m10 < -0.3 { "🔴" } else { "⚪" };
            println!("   10秒: {:.3}% {}", m10, m10_signal);
        }

        // 成交量信号
        println!("📊 成交量分析:");
        if let Some(ratio) = volume_ratio {
            let vol_signal = if ratio > 2.0 { "🟢 异常放量" } else if ratio > 1.5 { "🟡 放量" } else if ratio < 0.5 { "🔴 缩量" } else { "⚪ 正常" };
            println!("   成交量比率: {:.2}x {}", ratio, vol_signal);
        }
        if let Some(trend) = volume_trend {
            let trend_signal = if trend > 20.0 { "🟢 增长" } else if trend < -20.0 { "🔴 下降" } else { "⚪ 稳定" };
            println!("   成交量趋势: {:.1}% {}", trend, trend_signal);
        }

        println!("📈 统计: 总交易 {} 笔", self.stats.total_trades);
        println!("{}", "─".repeat(60));
    }

    /// 解析Binance交易数据
    fn parse_binance_trade(&self, data: &Value) -> Result<MarketData, Box<dyn std::error::Error>> {
        let symbol = data["s"].as_str().unwrap_or("UNKNOWN").to_string();
        let trade_id = data["t"].as_u64().unwrap_or(0).to_string();
        let price = data["p"].as_str().unwrap_or("0").parse::<f64>()?;
        let quantity = data["q"].as_str().unwrap_or("0").parse::<f64>()?;
        let is_buyer_maker = data["m"].as_bool().unwrap_or(false);
        let timestamp_ms = data["T"].as_u64().unwrap_or(0);
        
        let _timestamp = DateTime::from_timestamp_millis(timestamp_ms as i64)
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
        let ws_url = format!("wss://stream.binance.com:9443/ws/{}@trade", symbol_lower);
        
        info!("🔗 连接到Binance WebSocket: {}", ws_url);
        info!("📊 开始监控 {} 的实时交易信号...", self.symbol);
        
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
                Message::Ping(_payload) => {
                    debug!("收到Ping，发送Pong");
                    // 注意：这里需要发送Pong，但由于我们分离了stream，暂时忽略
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

    println!("🎯 Binance实时高频因子信号监控系统");
    println!("=====================================");
    println!("📊 监控交易对: BTCUSDT");
    println!("⏱️  信号输出频率: 每秒1次");
    println!("🔍 监控因子: OFI、价格动量、成交量分析");
    println!("=====================================\n");

    // 创建信号监控器
    let mut monitor = LiveSignalMonitor::new("BTCUSDT".to_string());
    
    // 开始监控
    monitor.start_monitoring().await?;

    Ok(())
}