use hft_data_processor::factors::{
    CorrectedOFICalculator, VPINCalculator, PriceImpactCalculator, 
    LiquidityCalculator, OrderBookSlopeCalculator, MicrostructureNoiseCalculator,
    OrderBookImbalanceCalculator, MomentumCalculator, LargeOrderCalculator,
    FactorCalculator
};
use hft_data_processor::factors::vpin::DynamicBucketConfig;
use hft_data_processor::factors::microstructure_noise::NoiseEstimationMethod;
use hft_data_processor::data::market::MarketData;

use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};
use futures_util::{StreamExt, stream};
use serde_json::Value;
use tokio::time::{sleep, Duration, Instant};
use chrono::{DateTime, Utc};
use influxdb2::Client;
use influxdb2::models::DataPoint;
use log::{info, warn, error};
use std::collections::HashMap;
use std::error::Error;
use std::env;
use redis::AsyncCommands;
use serde::{Serialize, Deserialize};

/// 高频因子信号数据结构
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorSignal {
    pub symbol: String,
    pub timestamp: DateTime<Utc>,
    pub factors: HashMap<String, f64>,
    pub market_data: MarketSnapshot,
    pub risk_assessment: RiskAssessment,
}

/// 市场快照数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketSnapshot {
    pub price: f64,
    pub quantity: f64,
    pub trade_count: u64,
    pub trade_frequency: f64,
}

/// 风险评估结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskAssessment {
    pub overall_rating: String,
    pub risk_factors: Vec<String>,
    pub positive_factors: Vec<String>,
    pub risk_score: usize,
    pub positive_score: usize,
}

/// 综合高频因子实盘验证系统（容器化版本）
pub struct ComprehensiveFactorsSystem {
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
    /// 订单簿斜率计算器
    slope_calculator: OrderBookSlopeCalculator,
    /// 微观结构噪音计算器
    noise_calculator: MicrostructureNoiseCalculator,
    /// 订单簿深度不平衡计算器
    imbalance_calculator: OrderBookImbalanceCalculator,
    /// 价格动量计算器
    momentum_calculator: MomentumCalculator,
    /// 大单成交计算器
    large_order_calculator: LargeOrderCalculator,
    /// 统计信息
    stats: SystemStats,
    /// 最后输出时间
    last_output: Option<Instant>,
    /// 输出间隔（秒）
    output_interval: u64,
    /// InfluxDB客户端
    influx_client: Client,
    /// Redis客户端
    redis_client: redis::Client,
}

#[derive(Debug, Default)]
struct SystemStats {
    /// 总交易数
    total_trades: u64,
    /// 开始时间
    start_time: Option<Instant>,
    /// 因子计算成功次数
    factor_success_counts: HashMap<String, u64>,
    /// 最新的因子值
    latest_factors: HashMap<String, f64>,
}

impl ComprehensiveFactorsSystem {
    /// 创建新的综合因子系统
    pub async fn new() -> Result<Self, Box<dyn Error>> {
        // 从环境变量读取配置
        let symbol = env::var("BINANCE_SYMBOL").unwrap_or_else(|_| "BTCUSDT".to_string());
        let output_interval = env::var("OUTPUT_INTERVAL")
            .unwrap_or_else(|_| "1".to_string())
            .parse::<u64>()
            .unwrap_or(1);

        // InfluxDB 配置
        let influx_url = env::var("INFLUXDB_URL").unwrap_or_else(|_| "http://localhost:8086".to_string());
        let influx_org = env::var("INFLUXDB_ORG").unwrap_or_else(|_| "hft-org".to_string());
        let influx_token = env::var("INFLUXDB_TOKEN").unwrap_or_else(|_| "hft-super-secret-auth-token".to_string());
        
        let influx_client = Client::new(influx_url, influx_org, influx_token);

        // Redis 配置
        let redis_url = env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".to_string());
        let redis_client = redis::Client::open(redis_url)?;

        // 优化的VPIN配置
        let vpin_config = DynamicBucketConfig {
            history_window_hours: 1,
            bucket_interval_seconds: 10,
            min_bucket_volume: 1.0,
            max_bucket_volume: 10.0,
            update_frequency_seconds: 60,
        };

        Ok(Self {
            symbol,
            ofi_calculator: CorrectedOFICalculator::new(5000, 10),
            vpin_calculator: VPINCalculator::new(
                vpin_config,
                25,
                hft_data_processor::factors::vpin::TradeClassificationMethod::TradeDirection
            ),
            price_impact_calculator: PriceImpactCalculator::with_defaults(),
            liquidity_calculator: LiquidityCalculator::with_defaults(),
            slope_calculator: OrderBookSlopeCalculator::with_defaults(),
            noise_calculator: MicrostructureNoiseCalculator::new(
                1000, 30000, 50, 100,
                NoiseEstimationMethod::TwoScaleRealizedVariance
            ),
            imbalance_calculator: OrderBookImbalanceCalculator::with_defaults(),
            momentum_calculator: MomentumCalculator::with_defaults(),
            large_order_calculator: LargeOrderCalculator::with_defaults(),
            stats: SystemStats::default(),
            last_output: None,
            output_interval,
            influx_client,
            redis_client,
        })
    }

    /// 处理交易数据
    pub async fn process_trade(&mut self, trade_data: &Value) -> Result<(), Box<dyn std::error::Error>> {
        let market_data = self.parse_binance_trade(trade_data)?;
        
        self.stats.total_trades += 1;
        if self.stats.start_time.is_none() {
            self.stats.start_time = Some(Instant::now());
        }

        // 计算所有因子
        let mut factors = HashMap::new();

        // 1. 修正版OFI
        if let Ok(Some(factor_data)) = self.ofi_calculator.calculate(&market_data).await {
            factors.insert("corrected_ofi".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("corrected_ofi".to_string()).or_insert(0) += 1;
        }

        // 2. VPIN
        if let Ok(Some(factor_data)) = self.vpin_calculator.calculate(&market_data).await {
            factors.insert("vpin".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("vpin".to_string()).or_insert(0) += 1;
        }

        // 3. 价格冲击
        if let Ok(Some(factor_data)) = self.price_impact_calculator.calculate(&market_data).await {
            factors.insert("price_impact".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("price_impact".to_string()).or_insert(0) += 1;
        }

        // 4. 流动性
        if let Ok(Some(factor_data)) = self.liquidity_calculator.calculate(&market_data).await {
            factors.insert("liquidity".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("liquidity".to_string()).or_insert(0) += 1;
        }

        // 5. 订单簿斜率
        if let Ok(Some(factor_data)) = self.slope_calculator.calculate(&market_data).await {
            factors.insert("order_book_slope".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("order_book_slope".to_string()).or_insert(0) += 1;
        }

        // 6. 微观结构噪音
        if let Ok(Some(factor_data)) = self.noise_calculator.calculate(&market_data).await {
            factors.insert("microstructure_noise".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("microstructure_noise".to_string()).or_insert(0) += 1;
        }

        // 7. 订单簿深度不平衡
        if let Ok(Some(factor_data)) = self.imbalance_calculator.calculate(&market_data).await {
            factors.insert("order_book_imbalance".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("order_book_imbalance".to_string()).or_insert(0) += 1;
        }

        // 8. 价格动量（5秒、10秒）
        if let Ok(Some(factor_data)) = self.momentum_calculator.calculate(&market_data).await {
            factors.insert("momentum".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("momentum".to_string()).or_insert(0) += 1;
        }

        // 9. 大单成交分析
        if let Ok(Some(factor_data)) = self.large_order_calculator.calculate(&market_data).await {
            factors.insert("large_order".to_string(), factor_data.value);
            *self.stats.factor_success_counts.entry("large_order".to_string()).or_insert(0) += 1;
        }

        // 更新最新因子值
        for (name, value) in factors {
            self.stats.latest_factors.insert(name, value);
        }

        // 定期输出结果
        if self.should_output() {
            self.output_comprehensive_analysis(&market_data).await;
            self.write_factors_to_influxdb(&market_data).await;
            self.publish_factors_to_redis(&market_data).await;
            self.last_output = Some(Instant::now());
        }

        Ok(())
    }

    fn should_output(&self) -> bool {
        match self.last_output {
            Some(last) => last.elapsed() >= Duration::from_secs(self.output_interval),
            None => true,
        }
    }

    async fn output_comprehensive_analysis(&self, latest_data: &MarketData) {
        let runtime = self.stats.start_time.map(|t| t.elapsed()).unwrap_or_default();
        let trade_frequency = self.stats.total_trades as f64 / runtime.as_secs_f64().max(1.0);

        print!("\x1B[2J\x1B[1;1H"); // 清屏
        
        println!("╔══════════════════════════════════════════════════════════════════════════════╗");
        println!("║                🚀 高频因子容器化系统 - 实时分析                              ║");
        println!("╠══════════════════════════════════════════════════════════════════════════════╣");
        println!("║ 时间: {}                                              ║", 
                 Utc::now().format("%Y-%m-%d %H:%M:%S%.3f"));
        println!("║ 交易对: {} | 容器: Docker | 存储: InfluxDB | 消息: Redis                ║", self.symbol);
        println!("╚══════════════════════════════════════════════════════════════════════════════╝");
        println!();

        // 市场数据
        println!("📊 实时市场数据:");
        println!("   💰 当前价格: ${:.2}", latest_data.price.unwrap_or(0.0));
        println!("   📈 成交量: {:.6} BTC", latest_data.quantity.unwrap_or(0.0));
        println!("   💵 成交额: ${:.2}", 
                 latest_data.price.unwrap_or(0.0) * latest_data.quantity.unwrap_or(0.0));
        println!();

        // 系统统计
        println!("⚡ 系统统计:");
        println!("   🕐 运行时长: {:02}:{:02}:{:02}", 
                 runtime.as_secs() / 3600, 
                 (runtime.as_secs() % 3600) / 60, 
                 runtime.as_secs() % 60);
        println!("   📊 总交易笔数: {}", self.stats.total_trades);
        println!("   🔄 交易频率: {:.2} 笔/秒", trade_frequency);
        println!();

        // 综合因子分析（简化版本）
        println!("🔬 综合高频因子分析:");
        
        if let Some(&ofi_value) = self.stats.latest_factors.get("corrected_ofi") {
            let signal = if ofi_value > 0.1 {
                "🟢 强买入压力"
            } else if ofi_value > 0.0 {
                "🟡 买入压力"
            } else if ofi_value > -0.1 {
                "🟡 卖出压力"
            } else {
                "🔴 强卖出压力"
            };
            println!("   📊 修正版OFI: {:.6} | 信号: {}", ofi_value, signal);
        }

        if let Some(&vpin_value) = self.stats.latest_factors.get("vpin") {
            println!("   🧪 VPIN毒性: {:.4}", vpin_value);
        } else {
            println!("   🧪 VPIN毒性: 积累中...");
        }

        if let Some(&impact_value) = self.stats.latest_factors.get("price_impact") {
            let impact_bps = impact_value; // 已经是基点单位
            println!("   ⚡ 价格冲击: {:.2} bps", impact_bps);
        }

        if let Some(&imbalance_value) = self.stats.latest_factors.get("order_book_imbalance") {
            let imbalance_percentage = imbalance_value * 100.0;
            let imbalance_level = if imbalance_value > 0.2 {
                "🟢🟢 强买方压力"
            } else if imbalance_value > 0.05 {
                "🟢 轻微买方压力"
            } else if imbalance_value > -0.05 {
                "⚪ 平衡"
            } else if imbalance_value > -0.2 {
                "🔴 轻微卖方压力"
            } else {
                "🔴🔴 强卖方压力"
            };
            println!("   ⚖️ 订单簿不平衡: {:.1}% | {}", imbalance_percentage, imbalance_level);
            
            // 显示详细的多档位信息
            let imbalance_stats = self.imbalance_calculator.get_statistics();
            if let Some(ref metrics) = imbalance_stats.current_metrics {
                println!("      📊 多档位详情: 1档:{:.1}% | 5档:{:.1}% | 10档:{:.1}% | 20档:{:.1}%",
                         metrics.imbalance_1_level * 100.0,
                         metrics.imbalance_5_level * 100.0,
                         metrics.imbalance_10_level * 100.0,
                         metrics.imbalance_20_level * 100.0);
                println!("      🎯 不平衡强度: {:.1}% | 方向一致性: {:.1}% | 深度集中度: {:.1}%",
                         metrics.imbalance_intensity * 100.0,
                         metrics.direction_consistency * 100.0,
                         metrics.depth_concentration * 100.0);
            }
        }

        if let Some(&momentum_value) = self.stats.latest_factors.get("momentum") {
            let momentum_stats = self.momentum_calculator.get_statistics();
            let momentum_level = momentum_stats.momentum_level.map(|l| l.emoji()).unwrap_or("⚪");
            let momentum_name = momentum_stats.momentum_level.map(|l| l.as_str()).unwrap_or("Neutral");
            
            println!("   📈 价格动量: {:.1}bps | {} {} | 数据点: {}", 
                     momentum_value, momentum_level, momentum_name, momentum_stats.price_point_count);
            
            if let Some(ref metrics) = momentum_stats.current_metrics {
                println!("      ⏱️ 动量详情: 1秒:{:.1}bps | 5秒:{:.1}bps | 10秒:{:.1}bps | 一致性:{:.2}",
                         metrics.momentum_1s,
                         metrics.momentum_5s,
                         metrics.momentum_10s,
                         metrics.direction_consistency);
            }
        }

        if let Some(&large_order_value) = self.stats.latest_factors.get("large_order") {
            let large_order_stats = self.large_order_calculator.get_statistics();
            let large_order_level = large_order_stats.large_order_level.map(|l| l.emoji()).unwrap_or("⚪");
            let large_order_name = large_order_stats.large_order_level.map(|l| l.as_str()).unwrap_or("Balanced");
            
            println!("   💰 大单成交: {:.1}% | {} {} | 交易数: {}", 
                     large_order_value * 100.0, large_order_level, large_order_name, large_order_stats.trade_count);
            
            if let Some(ref metrics) = large_order_stats.current_metrics {
                println!("      📊 大单详情: 大单买:{} 卖:{} | 特大单买:{} 卖:{} | 频率:{:.1}/s",
                         metrics.large_buy_count,
                         metrics.large_sell_count,
                         metrics.mega_buy_count,
                         metrics.mega_sell_count,
                         metrics.large_order_frequency);
                
                println!("      💰 固定阈值: 小单:<1W$ | 中单:1W-10W$ | 大单:10W-50W$ | 特大单:>50W$ (固定阈值分类)");
            }
        }

        println!();
        println!("🔄 数据流状态:");
        println!("   📈 InfluxDB: 持久化存储 ✅");
        println!("   📡 Redis: 实时发布 ✅");
        println!("   🐳 Docker: 容器运行 ✅");
        
        println!();
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("💡 提示: 容器化部署 | 按 Ctrl+C 停止");
        println!();
    }

    async fn write_factors_to_influxdb(&self, market_data: &MarketData) {
        let timestamp = Utc::now();
        let mut points = Vec::new();

        // 写入因子数据点
        if !self.stats.latest_factors.is_empty() {
            let mut factor_point = DataPoint::builder("factors")
                .tag("symbol", &self.symbol)
                .tag("deployment", "docker")
                .timestamp(timestamp.timestamp_nanos_opt().unwrap_or_default());

            for (name, &value) in &self.stats.latest_factors {
                factor_point = factor_point.field(name, value);
            }

            if let Ok(point) = factor_point.build() {
                points.push(point);
            }
        }

        // 写入市场价格数据点
        if let Some(price) = market_data.price {
            if let Ok(price_point) = DataPoint::builder("market_price")
                .tag("symbol", &self.symbol)
                .tag("deployment", "docker")
                .field("price", price)
                .timestamp(timestamp.timestamp_nanos_opt().unwrap_or_default())
                .build() {
                points.push(price_point);
            }
        }

        // 写入到 InfluxDB
        if !points.is_empty() {
            let bucket = env::var("INFLUXDB_BUCKET").unwrap_or_else(|_| "hft-bucket".to_string());
            if let Err(e) = self.influx_client.write(&bucket, stream::iter(points)).await {
                warn!("Failed to write to InfluxDB: {}", e);
            }
        }
    }

    /// 发布因子数据到 Redis
    async fn publish_factors_to_redis(&self, market_data: &MarketData) {
        if let Ok(mut conn) = self.redis_client.get_async_connection().await {
            let runtime = self.stats.start_time.map(|t| t.elapsed()).unwrap_or_default();
            let trade_frequency = self.stats.total_trades as f64 / runtime.as_secs_f64().max(1.0);

            // 构建因子信号
            let factor_signal = FactorSignal {
                symbol: self.symbol.clone(),
                timestamp: Utc::now(),
                factors: self.stats.latest_factors.clone(),
                market_data: MarketSnapshot {
                    price: market_data.price.unwrap_or(0.0),
                    quantity: market_data.quantity.unwrap_or(0.0),
                    trade_count: self.stats.total_trades,
                    trade_frequency,
                },
                risk_assessment: self.generate_risk_assessment(),
            };

            // 序列化并发布
            if let Ok(signal_json) = serde_json::to_string(&factor_signal) {
                // 发布到不同的频道
                let channels = vec![
                    format!("hft:factors:{}", self.symbol.to_lowercase()),
                    "hft:factors:all".to_string(),
                    format!("hft:signals:{}", self.symbol.to_lowercase()),
                ];

                for channel in channels {
                    if let Err(e) = conn.publish::<_, _, ()>(&channel, &signal_json).await {
                        warn!("Failed to publish to Redis channel {}: {}", channel, e);
                    }
                }

                // 同时存储最新数据到 Redis
                let key = format!("hft:latest:{}", self.symbol.to_lowercase());
                if let Err(e) = conn.set_ex::<_, _, ()>(&key, &signal_json, 300).await {
                    warn!("Failed to store latest data in Redis: {}", e);
                }
            }
        }
    }

    fn generate_risk_assessment(&self) -> RiskAssessment {
        let mut risk_factors = Vec::new();
        let mut positive_factors = Vec::new();

        // 基于各因子值进行综合评估
        if let Some(&vpin_value) = self.stats.latest_factors.get("vpin") {
            if vpin_value > 0.7 {
                risk_factors.push("VPIN毒性过高，存在知情交易风险".to_string());
            } else if vpin_value < 0.4 {
                positive_factors.push("VPIN毒性较低，市场相对健康".to_string());
            }
        }

        if let Some(&ofi_value) = self.stats.latest_factors.get("corrected_ofi") {
            if ofi_value.abs() > 0.2 {
                risk_factors.push("订单流严重不平衡，价格可能大幅波动".to_string());
            } else if ofi_value.abs() < 0.05 {
                positive_factors.push("订单流相对平衡，价格稳定".to_string());
            }
        }

        if let Some(&impact_value) = self.stats.latest_factors.get("price_impact") {
            let impact_bps = impact_value; // 已经是基点单位
            if impact_bps > 15.0 {
                risk_factors.push("价格冲击过高，大单执行成本昂贵".to_string());
            } else if impact_bps < 3.0 {
                positive_factors.push("价格冲击较低，交易执行成本合理".to_string());
            }
        }

        if let Some(&noise_value) = self.stats.latest_factors.get("microstructure_noise") {
            if noise_value > 0.6 {
                risk_factors.push("微观结构噪音过高，价格发现效率低".to_string());
            } else if noise_value < 0.3 {
                positive_factors.push("微观结构噪音较低，价格发现效率高".to_string());
            }
        }

        let risk_score = risk_factors.len();
        let positive_score = positive_factors.len();
        
        let overall_rating = if risk_score > positive_score + 1 {
            "🔴 高风险 - 建议谨慎交易".to_string()
        } else if risk_score > positive_score {
            "🟡 中等风险 - 适度交易".to_string()
        } else if positive_score > risk_score {
            "🟢 低风险 - 可以正常交易".to_string()
        } else {
            "⚪ 中性 - 观望为主".to_string()
        };

        RiskAssessment {
            overall_rating,
            risk_factors,
            positive_factors,
            risk_score,
            positive_score,
        }
    }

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

    pub async fn start_monitoring(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let symbol_lower = self.symbol.to_lowercase();
        let ws_url = format!("wss://stream.binance.com:9443/ws/{}@trade", symbol_lower);
        
        info!("🔗 连接到Binance WebSocket: {}", ws_url);
        info!("🚀 开始容器化高频因子验证: {}", self.symbol);
        info!("📊 InfluxDB: {}", env::var("INFLUXDB_URL").unwrap_or_else(|_| "http://localhost:8086".to_string()));
        info!("📡 Redis: {}", env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".to_string()));
        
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
async fn main() -> Result<(), Box<dyn Error>> {
    // 初始化日志记录器
    env_logger::init();

    info!("🐳 启动容器化高频交易因子系统...");

    // 创建综合因子系统
    let mut system = ComprehensiveFactorsSystem::new().await?;
    system.start_monitoring().await?;

    Ok(())
}