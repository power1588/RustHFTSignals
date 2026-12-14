use hft_data_processor::factors::{
    CorrectedOFICalculator, VPINCalculator, PriceImpactCalculator, 
    LiquidityCalculator, OrderBookSlopeCalculator, MicrostructureNoiseCalculator,
    OrderBookImbalanceCalculator, FactorCalculator, ToxicityLevel, SlopeLevel, 
    NoiseLevel, LiquidityLevel, ImbalanceLevel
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



/// 综合高频因子实盘验证系统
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
    /// 统计信息
    stats: SystemStats,
    /// 最后输出时间
    last_output: Option<Instant>,
    /// 输出间隔（秒）
    output_interval: u64,
    /// InfluxDB客户端
    influx_client: Client,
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
    pub fn new(symbol: String, output_interval: u64, influx_client: Client) -> Self {
        // 优化的VPIN配置 - 进一步增加桶容量以提高统计稳定性
        // 基于实际市场数据优化的VPIN配置
        // 参考：1小时BTC成交量约747.5BTC，平均每秒约0.208BTC
        // 5秒桶容量约1.04BTC，10秒桶容量约2.08BTC
        let vpin_config = DynamicBucketConfig {
            history_window_hours: 1,
            bucket_interval_seconds: 10,  // 10秒间隔
            min_bucket_volume: 1.0,       // 最小桶容量1.0 BTC (约5秒成交量)
            max_bucket_volume: 10.0,      // 最大桶容量10.0 BTC (约50秒成交量)
            update_frequency_seconds: 60, // 每分钟更新一次
        };

        Self {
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
            stats: SystemStats::default(),
            last_output: None,
            output_interval,
            influx_client,
        }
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

        // 更新最新因子值
        for (name, value) in factors {
            self.stats.latest_factors.insert(name, value);
        }

        // 定期输出结果
        if self.should_output() {
            self.output_comprehensive_analysis(&market_data).await;
            self.write_factors_to_influxdb(&market_data).await; // 写入 InfluxDB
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
        println!("║                    🚀 综合高频因子实盘验证系统                                ║");
        println!("╠══════════════════════════════════════════════════════════════════════════════╣");
        println!("║ 时间: {}                                              ║", 
                 Utc::now().format("%Y-%m-%d %H:%M:%S%.3f"));
        println!("║ 交易对: {}                                                              ║", self.symbol);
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

        // 综合因子分析
        println!("🔬 综合高频因子分析:");
        
        // 1. 修正版OFI
        if let Some(&ofi_value) = self.stats.latest_factors.get("corrected_ofi") {
            let ofi_stats = self.ofi_calculator.get_statistics();
            let signal = if ofi_value > 0.1 {
                "🟢 强买入压力"
            } else if ofi_value > 0.0 {
                "🟡 买入压力"
            } else if ofi_value > -0.1 {
                "🟡 卖出压力"
            } else {
                "🔴 强卖出压力"
            };
            println!("   📊 修正版OFI: {:.6} | 信号: {} | 快照数: {}", 
                     ofi_value, signal, ofi_stats.snapshot_count);
        } else {
            println!("   📊 修正版OFI: 计算中...");
        }

        // 2. VPIN
        if let Some(&vpin_value) = self.stats.latest_factors.get("vpin") {
            let vpin_stats = self.vpin_calculator.get_statistics();
            let toxicity_level = vpin_stats.toxicity_level.unwrap_or(ToxicityLevel::VeryLow);
            let toxicity_emoji = match toxicity_level {
                ToxicityLevel::VeryLow => "✅",
                ToxicityLevel::Low => "🟡",
                ToxicityLevel::Medium => "🟠",
                ToxicityLevel::High => "🔴",
            };
            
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

        // 3. 价格冲击
        if let Some(&impact_value) = self.stats.latest_factors.get("price_impact") {
            let impact_stats = self.price_impact_calculator.get_statistics();
            let impact_bps = impact_value; // 已经是基点单位
            
            // 重新设计的价格冲击等级分类
            let (impact_level, impact_emoji) = if impact_bps > 30.0 {
                ("极高冲击", "🔴🔴🔴")
            } else if impact_bps > 15.0 {
                ("高冲击", "🔴🔴")
            } else if impact_bps > 8.0 {
                ("中等冲击", "🟡🟡")
            } else if impact_bps > 3.0 {
                ("轻微冲击", "🟡")
            } else if impact_bps > 1.0 {
                ("低冲击", "🟢")
            } else {
                ("极低冲击", "🟢🟢")
            };
            
            // 显示详细的冲击分析
            if let Some(ref current_impact) = impact_stats.current_impact {
                println!("   ⚡ 价格冲击: {:.2} bps | 级别: {} {} | 交易数: {}", 
                         impact_bps, impact_emoji, impact_level, impact_stats.trade_count);
                println!("      📊 冲击分解: 临时:{:.2} bps | 永久:{:.2} bps | 置信度:{:.1}%",
                         current_impact.temporary_impact_bps,
                         current_impact.permanent_impact_bps,
                         current_impact.confidence * 100.0);
            } else {
                println!("   ⚡ 价格冲击: {:.2} bps | 级别: {} {} | 交易数: {}", 
                         impact_bps, impact_emoji, impact_level, impact_stats.trade_count);
            }
        } else {
            println!("   ⚡ 价格冲击: 分析中... (需要更多交易历史)");
        }

        // 4. 流动性
        if let Some(&liquidity_value) = self.stats.latest_factors.get("liquidity") {
            let liquidity_stats = self.liquidity_calculator.get_statistics();
            
            // 从当前指标中获取流动性等级
            let (liquidity_level, effective_spread) = if let Some(ref metrics) = liquidity_stats.current_metrics {
                (metrics.liquidity_level, metrics.effective_spread_bps)
            } else {
                (LiquidityLevel::VeryLow, 0.0)
            };
            
            let liquidity_emoji = match liquidity_level {
                LiquidityLevel::VeryHigh => "🌊🌊🌊",
                LiquidityLevel::High => "🌊🌊",
                LiquidityLevel::Medium => "🌊",
                LiquidityLevel::Low => "🏜️",
                LiquidityLevel::VeryLow => "🏜️🏜️",
            };
            
            println!("   💧 Amihud非流动性: {:.2} | 等级: {} {} | 有效价差: {:.2} bps", 
                     liquidity_value, liquidity_emoji, liquidity_level.as_str(), effective_spread);
        } else {
            println!("   💧 流动性度量: 计算中...");
        }

        // 5. 订单簿斜率
        if let Some(&slope_value) = self.stats.latest_factors.get("order_book_slope") {
            let slope_stats = self.slope_calculator.get_statistics();
            let slope_level = slope_stats.slope_level.unwrap_or(SlopeLevel::Moderate);
            let slope_emoji = match slope_level {
                SlopeLevel::VeryGentle => "📈✅",
                SlopeLevel::Gentle => "📈🟢",
                SlopeLevel::Moderate => "📈🟡",
                SlopeLevel::Steep => "📈🟠",
                SlopeLevel::VerySteep => "📈🔴",
            };
            
            let slope_interpretation = match slope_level {
                SlopeLevel::VeryGentle => "流动性极好",
                SlopeLevel::Gentle => "流动性良好",
                SlopeLevel::Moderate => "流动性一般",
                SlopeLevel::Steep => "流动性较差",
                SlopeLevel::VerySteep => "流动性极差",
            };
            
            println!("   📈 订单簿斜率: {:.2} | 等级: {} {} | 快照数: {} | {}", 
                     slope_value, slope_emoji, slope_level.as_str(), 
                     slope_stats.snapshot_count, slope_interpretation);
        } else {
            println!("   📈 订单簿斜率: 计算中... (需要更多订单簿数据)");
        }

        // 6. 微观结构噪音
        if let Some(&noise_value) = self.stats.latest_factors.get("microstructure_noise") {
            let noise_stats = self.noise_calculator.get_statistics();
            let noise_level = noise_stats.noise_level.unwrap_or(NoiseLevel::Medium);
            let noise_emoji = match noise_level {
                NoiseLevel::VeryLow => "🔇✅",
                NoiseLevel::Low => "🔉🟢",
                NoiseLevel::Medium => "🔊🟡",
                NoiseLevel::High => "📢🟠",
                NoiseLevel::VeryHigh => "📯🔴",
            };
            
            let noise_percentage = noise_value * 100.0;
            let noise_interpretation = match noise_level {
                NoiseLevel::VeryLow => "价格发现效率极高",
                NoiseLevel::Low => "价格发现效率较高",
                NoiseLevel::Medium => "价格发现效率一般",
                NoiseLevel::High => "存在较多噪音",
                NoiseLevel::VeryHigh => "噪音严重影响价格发现",
            };
            
            println!("   🔊 微观结构噪音: {:.1}% | 等级: {} {} | 观测数: {} | {}", 
                     noise_percentage, noise_emoji, noise_level.as_str(), 
                     noise_stats.observation_count, noise_interpretation);
        } else {
            println!("   🔊 微观结构噪音: 计算中... (需要更多价格观测)");
        }

        // 7. 订单簿深度不平衡
        if let Some(&imbalance_value) = self.stats.latest_factors.get("order_book_imbalance") {
            let imbalance_stats = self.imbalance_calculator.get_statistics();
            let imbalance_level = imbalance_stats.imbalance_level.unwrap_or(ImbalanceLevel::Balanced);
            let imbalance_emoji = imbalance_level.emoji();
            
            let imbalance_percentage = imbalance_value * 100.0;
            let imbalance_interpretation = match imbalance_level {
                ImbalanceLevel::ExtremeBuyBias => "极度买方压力，价格上涨概率高",
                ImbalanceLevel::StrongBuyBias => "强买方压力，倾向上涨",
                ImbalanceLevel::MildBuyBias => "轻微买方压力",
                ImbalanceLevel::Balanced => "买卖力量平衡",
                ImbalanceLevel::MildSellBias => "轻微卖方压力",
                ImbalanceLevel::StrongSellBias => "强卖方压力，倾向下跌",
                ImbalanceLevel::ExtremeSellBias => "极度卖方压力，价格下跌概率高",
            };
            
            // 显示多档位不平衡详情
            if let Some(ref metrics) = imbalance_stats.current_metrics {
                println!("   ⚖️ 订单簿不平衡: {:.1}% | 等级: {} {} | 快照数: {} | {}", 
                         imbalance_percentage, imbalance_emoji, imbalance_level.as_str(), 
                         imbalance_stats.snapshot_count, imbalance_interpretation);
                println!("      📊 多档位详情: 1档:{:.1}% | 5档:{:.1}% | 10档:{:.1}% | 20档:{:.1}%",
                         metrics.imbalance_1_level * 100.0,
                         metrics.imbalance_5_level * 100.0,
                         metrics.imbalance_10_level * 100.0,
                         metrics.imbalance_20_level * 100.0);
                println!("      🎯 不平衡强度: {:.1}% | 方向一致性: {:.1}% | 深度集中度: {:.1}%",
                         metrics.imbalance_intensity * 100.0,
                         metrics.direction_consistency * 100.0,
                         metrics.depth_concentration * 100.0);
            } else {
                println!("   ⚖️ 订单簿不平衡: {:.1}% | 等级: {} {} | 快照数: {} | {}", 
                         imbalance_percentage, imbalance_emoji, imbalance_level.as_str(), 
                         imbalance_stats.snapshot_count, imbalance_interpretation);
            }
        } else {
            println!("   ⚖️ 订单簿不平衡: 计算中... (需要更多订单簿数据)");
        }

        println!();

        // 因子计算统计
        println!("📈 因子计算统计:");
        let factor_names = vec![
            ("corrected_ofi", "修正版OFI"),
            ("vpin", "VPIN"),
            ("price_impact", "价格冲击"),
            ("liquidity", "流动性"),
            ("order_book_slope", "订单簿斜率"),
            ("microstructure_noise", "微观结构噪音"),
            ("order_book_imbalance", "订单簿不平衡"),
        ];

        for (key, display_name) in factor_names {
            let success_count = self.stats.factor_success_counts.get(key).unwrap_or(&0);
            let success_rate = if self.stats.total_trades > 0 {
                (*success_count as f64 / self.stats.total_trades as f64) * 100.0
            } else {
                0.0
            };
            println!("   {} {}: {} 次 ({:.1}%)", 
                     self.get_factor_emoji(key), display_name, success_count, success_rate);
        }

        println!();

        // 综合市场评估
        println!("🎯 综合市场评估:");
        self.output_market_assessment();

        println!();
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("💡 提示: 按 Ctrl+C 停止实盘验证");
        println!();
    }

    async fn write_factors_to_influxdb(&self, market_data: &MarketData) {
        let timestamp = Utc::now();

        let mut points = Vec::new();

        // 只有当有因子值时才写入因子数据点
        if !self.stats.latest_factors.is_empty() {
            let mut factor_point = DataPoint::builder("factors")
                .tag("symbol", &self.symbol)
                .timestamp(timestamp.timestamp_nanos_opt().unwrap_or_default());

            // 添加所有因子值
            for (name, &value) in &self.stats.latest_factors {
                factor_point = factor_point.field(name, value);
            }

            if let Ok(point) = factor_point.build() {
                points.push(point);
            }
        }

        // 构建市场价格数据点
        if let Some(price) = market_data.price {
            if let Ok(price_point) = DataPoint::builder("market_price")
                .tag("symbol", &self.symbol)
                .field("price", price)
                .timestamp(timestamp.timestamp_nanos_opt().unwrap_or_default())
                .build() {
                points.push(price_point);
            }
        }

        // 只有当有数据点时才写入
        if !points.is_empty() {
            if let Err(e) = self.influx_client.write("my-bucket", stream::iter(points)).await {
                warn!("Failed to write to InfluxDB: {}", e);
            }
        }
    }

    fn get_factor_emoji(&self, factor_name: &str) -> &'static str {
        match factor_name {
            "corrected_ofi" => "📊",
            "vpin" => "🧪",
            "price_impact" => "⚡",
            "liquidity" => "💧",
            "order_book_slope" => "📈",
            "microstructure_noise" => "🔊",
            "order_book_imbalance" => "⚖️",
            _ => "📋",
        }
    }

    fn output_market_assessment(&self) {
        let mut risk_factors = Vec::new();
        let mut positive_factors = Vec::new();

        // 基于各因子值进行综合评估
        if let Some(&vpin_value) = self.stats.latest_factors.get("vpin") {
            if vpin_value > 0.7 {
                risk_factors.push("VPIN毒性过高，存在知情交易风险");
            } else if vpin_value < 0.4 {
                positive_factors.push("VPIN毒性较低，市场相对健康");
            }
        }

        if let Some(&ofi_value) = self.stats.latest_factors.get("corrected_ofi") {
            if ofi_value.abs() > 0.2 {
                risk_factors.push("订单流严重不平衡，价格可能大幅波动");
            } else if ofi_value.abs() < 0.05 {
                positive_factors.push("订单流相对平衡，价格稳定");
            }
        }

        if let Some(&impact_value) = self.stats.latest_factors.get("price_impact") {
            let impact_bps = impact_value; // 已经是基点单位
            if impact_bps > 15.0 {
                risk_factors.push("价格冲击过高，大单执行成本昂贵");
            } else if impact_bps < 3.0 {
                positive_factors.push("价格冲击较低，交易执行成本合理");
            }
        }

        if let Some(&noise_value) = self.stats.latest_factors.get("microstructure_noise") {
            if noise_value > 0.6 {
                risk_factors.push("微观结构噪音过高，价格发现效率低");
            } else if noise_value < 0.3 {
                positive_factors.push("微观结构噪音较低，价格发现效率高");
            }
        }

        // 输出风险因素
        if !risk_factors.is_empty() {
            println!("   ⚠️ 风险提示:");
            for (i, risk) in risk_factors.iter().enumerate() {
                println!("      {}. {}", i + 1, risk);
            }
        }

        // 输出积极因素
        if !positive_factors.is_empty() {
            println!("   ✅ 积极信号:");
            for (i, positive) in positive_factors.iter().enumerate() {
                println!("      {}. {}", i + 1, positive);
            }
        }

        // 综合评级
        let risk_score = risk_factors.len();
        let positive_score = positive_factors.len();
        
        let overall_assessment = if risk_score > positive_score + 1 {
            "🔴 高风险 - 建议谨慎交易"
        } else if risk_score > positive_score {
            "🟡 中等风险 - 适度交易"
        } else if positive_score > risk_score {
            "🟢 低风险 - 可以正常交易"
        } else {
            "⚪ 中性 - 观望为主"
        };

        println!("   🎯 综合评级: {}", overall_assessment);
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
        info!("🚀 开始综合高频因子实盘验证: {}", self.symbol);
        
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

    let influx_url = "http://localhost:8086";
    let influx_org = "my-org";
    let influx_bucket = "my-bucket";
    let influx_token = "my-super-secret-auth-token";
    let client = Client::new(influx_url, influx_org, influx_token);

    // 创建综合因子系统
    let mut system = ComprehensiveFactorsSystem::new(
        "BTCUSDT".to_string(), 1, client);
    system.start_monitoring().await?;

    Ok(())
}