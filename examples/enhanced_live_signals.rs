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
use std::collections::VecDeque;

/// 增强版高频因子信号监控器
pub struct EnhancedLiveSignalMonitor {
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
    /// 大单检测器
    large_order_detector: LargeOrderDetector,
    /// 连续单边成交检测器
    consecutive_direction_detector: ConsecutiveDirectionDetector,
    /// 价格跳跃检测器
    price_jump_detector: PriceJumpDetector,
    /// 统计信息
    stats: SignalStats,
    /// 上次输出时间
    last_output: Option<Instant>,
}

/// 价格动量计算器
#[derive(Debug)]
pub struct PriceMomentumCalculator {
    prices: VecDeque<(DateTime<Utc>, f64)>,
    window_size: usize,
}

impl PriceMomentumCalculator {
    pub fn new(window_size: usize) -> Self {
        Self {
            prices: VecDeque::with_capacity(window_size + 10),
            window_size,
        }
    }

    pub fn add_price(&mut self, timestamp: DateTime<Utc>, price: f64) {
        self.prices.push_back((timestamp, price));
        
        // 保持窗口大小
        while self.prices.len() > self.window_size {
            self.prices.pop_front();
        }
    }

    pub fn calculate_momentum(&self, period_seconds: i64) -> Option<f64> {
        if self.prices.len() < 2 {
            return None;
        }

        let current_time = self.prices.back()?.0;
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

        if let (Some(old_price), Some((_, current_price))) = (best_match, self.prices.back()) {
            Some((current_price - old_price) / old_price * 100.0) // 百分比变化
        } else {
            None
        }
    }
}

/// 成交量分析器
#[derive(Debug)]
pub struct VolumeAnalyzer {
    volumes: VecDeque<(DateTime<Utc>, f64)>,
    window_size: usize,
}

impl VolumeAnalyzer {
    pub fn new(window_size: usize) -> Self {
        Self {
            volumes: VecDeque::with_capacity(window_size + 10),
            window_size,
        }
    }

    pub fn add_volume(&mut self, timestamp: DateTime<Utc>, volume: f64) {
        self.volumes.push_back((timestamp, volume));
        
        while self.volumes.len() > self.window_size {
            self.volumes.pop_front();
        }
    }

    pub fn calculate_volume_ratio(&self) -> Option<f64> {
        if self.volumes.len() < 10 {
            return None;
        }

        let recent_volume = self.volumes.back()?.1;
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

/// 大单检测器
#[derive(Debug)]
pub struct LargeOrderDetector {
    volumes: VecDeque<f64>,
    window_size: usize,
    large_order_threshold_percentile: f64, // 分位数阈值
}

impl LargeOrderDetector {
    pub fn new(window_size: usize, percentile: f64) -> Self {
        Self {
            volumes: VecDeque::with_capacity(window_size + 10),
            window_size,
            large_order_threshold_percentile: percentile,
        }
    }

    pub fn add_volume(&mut self, volume: f64) {
        self.volumes.push_back(volume);
        
        while self.volumes.len() > self.window_size {
            self.volumes.pop_front();
        }
    }

    pub fn is_large_order(&self, current_volume: f64) -> Option<(bool, f64)> {
        if self.volumes.len() < 50 { // 需要足够的历史数据
            return None;
        }

        let threshold = self.calculate_percentile(self.large_order_threshold_percentile)?;
        let is_large = current_volume > threshold;
        Some((is_large, threshold))
    }

    fn calculate_percentile(&self, percentile: f64) -> Option<f64> {
        if self.volumes.is_empty() {
            return None;
        }

        let mut sorted_volumes: Vec<f64> = self.volumes.iter().cloned().collect();
        sorted_volumes.sort_by(|a, b| a.partial_cmp(b).unwrap());
        
        let index = ((percentile / 100.0) * (sorted_volumes.len() - 1) as f64) as usize;
        Some(sorted_volumes[index.min(sorted_volumes.len() - 1)])
    }

    pub fn get_volume_percentile(&self, volume: f64) -> Option<f64> {
        if self.volumes.is_empty() {
            return None;
        }

        let count_below = self.volumes.iter().filter(|&&v| v < volume).count();
        Some((count_below as f64 / self.volumes.len() as f64) * 100.0)
    }
}

/// 连续单边成交检测器
#[derive(Debug)]
pub struct ConsecutiveDirectionDetector {
    trades: VecDeque<(DateTime<Utc>, bool)>, // (时间戳, 是否买方主动)
    window_size: usize,
}

impl ConsecutiveDirectionDetector {
    pub fn new(window_size: usize) -> Self {
        Self {
            trades: VecDeque::with_capacity(window_size + 10),
            window_size,
        }
    }

    pub fn add_trade(&mut self, timestamp: DateTime<Utc>, is_buyer_maker: bool) {
        // 注意：is_buyer_maker为true表示买方是挂单方，即卖方主动成交
        let is_buy_aggressive = !is_buyer_maker;
        self.trades.push_back((timestamp, is_buy_aggressive));
        
        while self.trades.len() > self.window_size {
            self.trades.pop_front();
        }
    }

    pub fn analyze_consecutive_direction(&self, period_seconds: i64) -> Option<(i32, f64)> {
        if self.trades.len() < 5 {
            return None;
        }

        let current_time = self.trades.back()?.0;
        let cutoff_time = current_time - chrono::Duration::seconds(period_seconds);
        
        let recent_trades: Vec<bool> = self.trades
            .iter()
            .filter(|(timestamp, _)| *timestamp > cutoff_time)
            .map(|(_, is_buy)| *is_buy)
            .collect();

        if recent_trades.len() < 3 {
            return None;
        }

        // 计算最长连续方向
        let mut max_consecutive = 0;
        let mut current_consecutive = 1;
        let mut last_direction = recent_trades[0];
        
        for &direction in recent_trades.iter().skip(1) {
            if direction == last_direction {
                current_consecutive += 1;
            } else {
                max_consecutive = max_consecutive.max(current_consecutive);
                current_consecutive = 1;
                last_direction = direction;
            }
        }
        max_consecutive = max_consecutive.max(current_consecutive);

        // 计算买卖比例
        let buy_count = recent_trades.iter().filter(|&&is_buy| is_buy).count();
        let buy_ratio = buy_count as f64 / recent_trades.len() as f64;

        // 返回连续长度和方向偏向
        let direction_bias = if last_direction { max_consecutive } else { -max_consecutive };
        Some((direction_bias, buy_ratio))
    }
}

/// 价格跳跃检测器
#[derive(Debug)]
pub struct PriceJumpDetector {
    prices: VecDeque<f64>,
    window_size: usize,
}

impl PriceJumpDetector {
    pub fn new(window_size: usize) -> Self {
        Self {
            prices: VecDeque::with_capacity(window_size + 10),
            window_size,
        }
    }

    pub fn add_price(&mut self, price: f64) {
        self.prices.push_back(price);
        
        while self.prices.len() > self.window_size {
            self.prices.pop_front();
        }
    }

    pub fn detect_price_jump(&self, current_price: f64) -> Option<(bool, f64)> {
        if self.prices.len() < 20 {
            return None;
        }

        // 计算历史价格的标准差
        let mean: f64 = self.prices.iter().sum::<f64>() / self.prices.len() as f64;
        let variance: f64 = self.prices.iter()
            .map(|price| (price - mean).powi(2))
            .sum::<f64>() / self.prices.len() as f64;
        let std_dev = variance.sqrt();

        if std_dev == 0.0 {
            return None;
        }

        // 计算当前价格相对于均值的标准差倍数
        let z_score = (current_price - mean) / std_dev;
        let is_jump = z_score.abs() > 2.0; // 2个标准差以上认为是跳跃
        
        Some((is_jump, z_score))
    }
}

/// 信号统计
#[derive(Debug, Default)]
pub struct SignalStats {
    pub total_trades: u64,
    pub total_signals: u64,
    pub buy_signals: u64,
    pub sell_signals: u64,
    pub large_orders: u64,
    pub consecutive_signals: u64,
    pub price_jumps: u64,
}

impl EnhancedLiveSignalMonitor {
    pub fn new(symbol: String) -> Self {
        Self {
            symbol,
            ofi_calculator: OrderFlowImbalanceCalculator::new(5000, 10), // 5秒窗口，10笔阈值
            zscore_calculator: ZScoreCalculator::new(ZScoreConfig::default()),
            signal_generator: SignalGenerator::new(1.5, -1.5, 0.1, 1.0),
            price_momentum: PriceMomentumCalculator::new(1000),
            volume_analyzer: VolumeAnalyzer::new(1000),
            large_order_detector: LargeOrderDetector::new(1000, 90.0), // 90分位数作为大单阈值
            consecutive_direction_detector: ConsecutiveDirectionDetector::new(500),
            price_jump_detector: PriceJumpDetector::new(200),
            stats: SignalStats::default(),
            last_output: None,
        }
    }

    /// 处理交易数据并计算因子
    pub async fn process_trade(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        // 解析Binance交易数据
        let market_data = self.parse_binance_trade(trade_data)?;
        
        // 更新各种分析器的数据
        if let (Some(price), Some(volume)) = (market_data.price, market_data.quantity) {
            self.price_momentum.add_price(market_data.timestamp, price);
            self.volume_analyzer.add_volume(market_data.timestamp, volume);
            self.large_order_detector.add_volume(volume);
            self.price_jump_detector.add_price(price);
        }

        // 添加交易方向信息
        if let Some(is_buyer_maker) = market_data.is_buyer_maker {
            self.consecutive_direction_detector.add_trade(market_data.timestamp, is_buyer_maker);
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

        // 大单检测
        let large_order_info = if let Some(volume) = market_data.quantity {
            self.large_order_detector.is_large_order(volume)
        } else {
            None
        };

        // 连续单边成交检测
        let consecutive_info = self.consecutive_direction_detector.analyze_consecutive_direction(10);

        // 价格跳跃检测
        let price_jump_info = if let Some(price) = market_data.price {
            self.price_jump_detector.detect_price_jump(price)
        } else {
            None
        };

        // 更新统计
        self.stats.total_trades += 1;
        if let Some((is_large, _)) = large_order_info {
            if is_large {
                self.stats.large_orders += 1;
            }
        }
        if let Some((consecutive, _)) = consecutive_info {
            if consecutive.abs() >= 5 {
                self.stats.consecutive_signals += 1;
            }
        }
        if let Some((is_jump, _)) = price_jump_info {
            if is_jump {
                self.stats.price_jumps += 1;
            }
        }

        // 输出信号（每秒最多输出一次）
        if self.should_output_signal() {
            self.output_enhanced_signals(
                &market_data,
                ofi_signal,
                momentum_1s,
                momentum_5s,
                momentum_10s,
                volume_ratio,
                volume_trend,
                large_order_info,
                consecutive_info,
                price_jump_info,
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

    /// 输出增强信号到控制台
    async fn output_enhanced_signals(
        &mut self,
        market_data: &MarketData,
        ofi_signal: Option<(f64, f64)>,
        momentum_1s: Option<f64>,
        momentum_5s: Option<f64>,
        momentum_10s: Option<f64>,
        volume_ratio: Option<f64>,
        volume_trend: Option<f64>,
        large_order_info: Option<(bool, f64)>,
        consecutive_info: Option<(i32, f64)>,
        price_jump_info: Option<(bool, f64)>,
    ) {
        let timestamp = market_data.timestamp.format("%H:%M:%S");
        let price = market_data.price.unwrap_or(0.0);
        let volume = market_data.quantity.unwrap_or(0.0);

        println!("\n🚀 === {} 增强高频因子信号 === {}", self.symbol, timestamp);
        println!("💰 当前价格: ${:.2} | 成交量: {:.4}", price, volume);
        
        // 修复后的OFI信号判断逻辑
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

        // 成交量分析
        println!("📊 成交量分析:");
        if let Some(ratio) = volume_ratio {
            let vol_signal = if ratio > 2.0 { "🟢 异常放量" } else if ratio > 1.5 { "🟡 放量" } else if ratio < 0.5 { "🔴 缩量" } else { "⚪ 正常" };
            println!("   成交量比率: {:.2}x {}", ratio, vol_signal);
        }
        if let Some(trend) = volume_trend {
            let trend_signal = if trend > 20.0 { "🟢 增长" } else if trend < -20.0 { "🔴 下降" } else { "⚪ 稳定" };
            println!("   成交量趋势: {:.1}% {}", trend, trend_signal);
        }

        // 大单检测
        if let Some((is_large, threshold)) = large_order_info {
            let large_signal = if is_large { "🔥 大单" } else { "⚪ 普通" };
            let percentile = self.large_order_detector.get_volume_percentile(volume).unwrap_or(0.0);
            println!("💎 大单检测: {} | 阈值: {:.4} | 分位数: {:.1}%", large_signal, threshold, percentile);
        }

        // 连续单边成交
        if let Some((consecutive, buy_ratio)) = consecutive_info {
            let direction_str = if consecutive > 0 {
                format!("🟢 连续买入 {}", consecutive)
            } else if consecutive < 0 {
                format!("🔴 连续卖出 {}", consecutive.abs())
            } else {
                "⚪ 交替成交".to_string()
            };
            println!("🔄 连续方向: {} | 买入比例: {:.1}%", direction_str, buy_ratio * 100.0);
        }

        // 价格跳跃检测
        if let Some((is_jump, z_score)) = price_jump_info {
            let jump_signal = if is_jump {
                if z_score > 0.0 { "🚀 向上跳跃" } else { "📉 向下跳跃" }
            } else {
                "⚪ 正常波动"
            };
            println!("⚡ 价格跳跃: {} | Z-Score: {:.2}", jump_signal, z_score);
        }

        println!("📈 统计: 总交易 {} | 大单 {} | 连续信号 {} | 价格跳跃 {}", 
                 self.stats.total_trades, self.stats.large_orders, 
                 self.stats.consecutive_signals, self.stats.price_jumps);
        println!("{}", "─".repeat(80));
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
        info!("📊 开始监控 {} 的增强实时交易信号...", self.symbol);
        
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

    println!("🎯 Binance增强实时高频因子信号监控系统");
    println!("==========================================");
    println!("📊 监控交易对: BTCUSDT");
    println!("⏱️  信号输出频率: 每秒1次");
    println!("🔍 监控因子: OFI、价格动量、成交量分析、大单检测、连续单边、价格跳跃");
    println!("🔧 修复: OFI信号判断逻辑已优化");
    println!("==========================================\n");

    // 创建增强信号监控器
    let mut monitor = EnhancedLiveSignalMonitor::new("BTCUSDT".to_string());
    
    // 开始监控
    monitor.start_monitoring().await?;

    Ok(())
}