use hft_data_processor::connector::BinanceConnector;
use hft_data_processor::data::market::MarketData;
use hft_data_processor::factors::{FactorCalculator, ofi::OrderFlowImbalanceCalculator, zscore::{ZScoreCalculator, ZScoreConfig}};
use hft_data_processor::signals::{SignalGeneratorTrait, generator::SignalGenerator};
use hft_data_processor::redis::SignalPublisher;
use hft_data_processor::data::InstrumentedBinarySerializer;
use hft_data_processor::infrastructure::logging;
use hft_data_processor::config::LoggingConfig;

use tokio::time::{sleep, Duration, Instant};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{info, warn, error, debug};

/// 实时交易系统配置
#[derive(Debug, Clone)]
pub struct RealTimeTradingConfig {
    /// 交易对
    pub symbol: String,
    /// WebSocket URL
    pub ws_url: String,
    /// Redis URL
    pub redis_url: String,
    /// Redis频道
    pub redis_channel: String,
    /// OFI窗口大小 (毫秒)
    pub ofi_window_ms: u64,
    /// OFI阈值
    pub ofi_threshold: usize,
    /// 信号生成阈值
    pub signal_buy_threshold: f64,
    pub signal_sell_threshold: f64,
    /// 是否启用Redis发布
    pub enable_redis: bool,
}

impl Default for RealTimeTradingConfig {
    fn default() -> Self {
        Self {
            symbol: "BTCUSDT".to_string(),
            ws_url: "wss://stream.binance.com:9443/ws/btcusdt@trade".to_string(),
            redis_url: "redis://127.0.0.1:6379".to_string(),
            redis_channel: "hft_signals".to_string(),
            ofi_window_ms: 1000, // 1秒窗口
            ofi_threshold: 5,
            signal_buy_threshold: 2.0,
            signal_sell_threshold: -2.0,
            enable_redis: false, // 默认关闭Redis，避免连接错误
        }
    }
}

/// 实时交易系统
pub struct RealTimeTradingSystem {
    config: RealTimeTradingConfig,
    ofi_calculator: OrderFlowImbalanceCalculator,
    zscore_calculator: ZScoreCalculator,
    signal_generator: SignalGenerator,
    signal_publisher: Option<SignalPublisher>,
    serializer: InstrumentedBinarySerializer,
    stats: TradingStats,
}

/// 交易统计信息
#[derive(Debug, Default)]
pub struct TradingStats {
    pub total_trades: u64,
    pub total_signals: u64,
    pub buy_signals: u64,
    pub sell_signals: u64,
    pub avg_processing_time_ns: f64,
    pub max_processing_time_ns: u64,
    pub start_time: Option<Instant>,
}

impl TradingStats {
    pub fn update_processing_time(&mut self, time_ns: u64) {
        self.avg_processing_time_ns = 
            (self.avg_processing_time_ns * self.total_trades as f64 + time_ns as f64) / 
            (self.total_trades + 1) as f64;
        self.max_processing_time_ns = self.max_processing_time_ns.max(time_ns);
    }

    pub fn print_stats(&self) {
        let elapsed = self.start_time.map(|t| t.elapsed()).unwrap_or_default();
        let trades_per_sec = if elapsed.as_secs() > 0 {
            self.total_trades as f64 / elapsed.as_secs_f64()
        } else {
            0.0
        };

        info!("=== 实时交易统计 ===");
        info!("运行时间: {:?}", elapsed);
        info!("总交易笔数: {}", self.total_trades);
        info!("总信号数: {}", self.total_signals);
        info!("买入信号: {}", self.buy_signals);
        info!("卖出信号: {}", self.sell_signals);
        info!("交易频率: {:.2} 笔/秒", trades_per_sec);
        info!("平均处理延迟: {:.2} μs", self.avg_processing_time_ns / 1000.0);
        info!("最大处理延迟: {:.2} μs", self.max_processing_time_ns as f64 / 1000.0);
    }
}

impl RealTimeTradingSystem {
    /// 创建新的实时交易系统
    pub async fn new(config: RealTimeTradingConfig) -> Result<Self, Box<dyn std::error::Error>> {
        info!("初始化实时交易系统...");
        info!("配置: {:?}", config);

        // 初始化组件
        let ofi_calculator = OrderFlowImbalanceCalculator::new(config.ofi_window_ms, config.ofi_threshold);
        let zscore_calculator = ZScoreCalculator::new(ZScoreConfig::default());
        let signal_generator = SignalGenerator::new(
            config.signal_buy_threshold,
            config.signal_sell_threshold,
            0.1, // 最小信号强度
            1.0, // 最大信号强度
        );

        // 初始化Redis发布器（如果启用）
        let signal_publisher = if config.enable_redis {
            match SignalPublisher::new(&config.redis_url, config.redis_channel.clone()) {
                Ok(publisher) => {
                    if let Err(e) = publisher.test_connection() {
                        warn!("Redis连接测试失败: {}，将禁用Redis发布功能", e);
                        None
                    } else {
                        info!("Redis连接成功，信号将发布到频道: {}", config.redis_channel);
                        Some(publisher)
                    }
                }
                Err(e) => {
                    warn!("创建Redis发布器失败: {}，将禁用Redis发布功能", e);
                    None
                }
            }
        } else {
            info!("Redis发布功能已禁用");
            None
        };

        let serializer = InstrumentedBinarySerializer::new(2048);
        let mut stats = TradingStats::default();
        stats.start_time = Some(Instant::now());

        Ok(Self {
            config,
            ofi_calculator,
            zscore_calculator,
            signal_generator,
            signal_publisher,
            serializer,
            stats,
        })
    }

    /// 处理交易数据
    async fn process_trade_data(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        let start_time = Instant::now();

        // 解析交易数据
        let market_data = self.parse_binance_trade(trade_data)?;
        
        debug!("收到交易数据: {} @ {} 数量: {}", 
               market_data.symbol, 
               market_data.price.unwrap_or(0.0), 
               market_data.quantity.unwrap_or(0.0));

        // 计算OFI因子
        if let Ok(Some(ofi_factor)) = self.ofi_calculator.calculate(&market_data).await {
            debug!("OFI因子: {:.6}", ofi_factor.value);

            // 计算Z-Score
            if let Ok(Some(zscore_result)) = self.zscore_calculator.calculate_zscore(&ofi_factor) {
                debug!("Z-Score: {:.6}", zscore_result.z_score);

                // 生成交易信号
                if let Ok(Some(signal)) = self.signal_generator.generate(&ofi_factor).await {
                    info!("🚨 生成交易信号: {:?} 强度: {:.3} 符号: {}", 
                          signal.signal_type, signal.strength, signal.symbol);

                    // 更新统计
                    self.stats.total_signals += 1;
                    match signal.signal_type {
                        hft_data_processor::data::signal::SignalType::Buy => self.stats.buy_signals += 1,
                        hft_data_processor::data::signal::SignalType::Sell => self.stats.sell_signals += 1,
                        _ => {}
                    }

                    // 序列化信号
                    let _serialized = self.serializer.serialize_signal(&signal)?;
                    debug!("信号序列化完成，大小: {} 字节", _serialized.len());

                    // 发布到Redis（如果启用）
                    if let Some(ref publisher) = self.signal_publisher {
                        if let Err(e) = publisher.publish_signal(&signal).await {
                            warn!("Redis信号发布失败: {}", e);
                        } else {
                            debug!("信号已发布到Redis频道: {}", self.config.redis_channel);
                        }
                    }
                }
            }
        }

        // 更新统计
        self.stats.total_trades += 1;
        let processing_time = start_time.elapsed().as_nanos() as u64;
        self.stats.update_processing_time(processing_time);

        // 每1000笔交易打印一次统计
        if self.stats.total_trades % 1000 == 0 {
            self.stats.print_stats();
            
            // 打印序列化统计
            let ser_stats = self.serializer.stats();
            info!("序列化统计 - 次数: {}, 平均时间: {:.2} ns, 平均大小: {:.2} bytes",
                  ser_stats.serialize_count,
                  ser_stats.avg_serialize_time_ns(),
                  ser_stats.avg_serialized_size());
        }

        Ok(())
    }

    /// 解析Binance交易数据
    fn parse_binance_trade(&self, data: &Value) -> Result<MarketData, Box<dyn std::error::Error>> {
        let symbol = data["s"].as_str().unwrap_or("UNKNOWN").to_string();
        let trade_id = data["t"].as_u64().unwrap_or(0).to_string();
        let price = data["p"].as_str().unwrap_or("0").parse::<f64>()?;
        let quantity = data["q"].as_str().unwrap_or("0").parse::<f64>()?;
        let is_buyer_maker = data["m"].as_bool().unwrap_or(false);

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

    /// 运行实时交易系统
    pub async fn run(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        info!("🚀 启动实时交易系统");
        info!("连接到: {}", self.config.ws_url);
        info!("监控交易对: {}", self.config.symbol);

        // 创建WebSocket连接器
        let connector = BinanceConnector::new(self.config.ws_url.clone());

        // 在单独的任务中运行WebSocket连接
        let system = Arc::new(Mutex::new(self));
        
        tokio::select! {
            result = Self::run_websocket_connection(connector, system.clone()) => {
                match result {
                    Ok(_) => info!("WebSocket连接正常结束"),
                    Err(e) => error!("WebSocket连接错误: {}", e),
                }
            }
            _ = Self::run_stats_reporter(system.clone()) => {
                info!("统计报告任务结束");
            }
        }

        Ok(())
    }

    /// 运行WebSocket连接
    async fn run_websocket_connection(
        _connector: BinanceConnector,
        system: Arc<Mutex<&mut RealTimeTradingSystem>>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // 这里我们需要模拟WebSocket数据，因为实际的WebSocket连接需要更复杂的实现
        info!("开始模拟实时交易数据流...");
        
        let mut counter = 0u64;
        loop {
            // 模拟交易数据
            let mock_trade = serde_json::json!({
                "e": "trade",
                "E": chrono::Utc::now().timestamp_millis(),
                "s": "BTCUSDT",
                "t": counter,
                "p": format!("{:.2}", 50000.0 + (counter as f64 * 0.1) % 1000.0 - 500.0),
                "q": format!("{:.4}", 0.1 + (counter as f64 * 0.001) % 2.0),
                "b": counter,
                "a": counter + 1,
                "T": chrono::Utc::now().timestamp_millis(),
                "m": counter % 2 == 0,
                "M": true
            });

            // 处理交易数据
            {
                let mut system_guard = system.lock().await;
                if let Err(e) = system_guard.process_trade_data(&mock_trade).await {
                    warn!("处理交易数据失败: {}", e);
                }
            }

            counter += 1;
            
            // 模拟高频数据，每10ms一笔交易
            sleep(Duration::from_millis(10)).await;
            
            // 运行10000笔后停止演示
            if counter >= 10000 {
                info!("演示完成，共处理 {} 笔交易", counter);
                break;
            }
        }

        Ok(())
    }

    /// 运行统计报告任务
    async fn run_stats_reporter(system: Arc<Mutex<&mut RealTimeTradingSystem>>) {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        
        loop {
            interval.tick().await;
            let system_guard = system.lock().await;
            system_guard.stats.print_stats();
        }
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
    
    info!("🎯 高频交易实时数据处理Demo");
    info!("==================================");

    // 创建配置
    let config = RealTimeTradingConfig {
        symbol: "BTCUSDT".to_string(),
        ws_url: "wss://stream.binance.com:9443/ws/btcusdt@trade".to_string(),
        redis_url: "redis://127.0.0.1:6379".to_string(),
        redis_channel: "hft_signals_demo".to_string(),
        ofi_window_ms: 1000, // 1秒窗口
        ofi_threshold: 3,
        signal_buy_threshold: 1.5,
        signal_sell_threshold: -1.5,
        enable_redis: false, // 可以设置为true来启用Redis
    };

    // 创建并运行交易系统
    let mut trading_system = RealTimeTradingSystem::new(config).await?;
    
    info!("系统初始化完成，开始实时数据处理...");
    trading_system.run().await?;

    info!("Demo运行完成！");
    Ok(())
}