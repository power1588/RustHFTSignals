pub mod ofi;
pub mod zscore;
pub mod corrected_ofi;
pub mod vpin;
pub mod price_impact;
pub mod liquidity;
pub mod order_book_slope;
pub mod microstructure_noise;

use crate::data::market::MarketData;
use crate::data::factor::FactorData;
use crate::infrastructure::error::HftResult;
use async_trait::async_trait;

/// 因子计算器的统一接口
/// 
/// 所有高频因子计算器都必须实现此trait，确保统一的接口和行为
#[async_trait]
pub trait FactorCalculator: Send + Sync {
    /// 计算因子值
    /// 
    /// # Arguments
    /// * `data` - 市场数据
    /// 
    /// # Returns
    /// * `Ok(Some(FactorData))` - 成功计算出因子值
    /// * `Ok(None)` - 数据不足，无法计算
    /// * `Err(HftError)` - 计算过程中发生错误
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>>;
}

// 重新导出主要的因子计算器
pub use corrected_ofi::{CorrectedOFICalculator, BookSnapshot, OFIStatistics};
pub use vpin::{VPINCalculator, VolumeBucket, VPINStatistics, ToxicityLevel, TradeClassificationMethod};
pub use price_impact::{PriceImpactCalculator, PriceImpactResult, PriceImpactStatistics, TradeRecord as PriceTradeRecord};
pub use liquidity::{LiquidityCalculator, LiquidityMetrics, LiquidityLevel, LiquidityStatistics, TradeRecord as LiquidityTradeRecord};
pub use order_book_slope::{OrderBookSlopeCalculator, SlopeMetrics, SlopeLevel, OrderBookSlopeStatistics, OrderBookSnapshot};
pub use microstructure_noise::{MicrostructureNoiseCalculator, NoiseMetrics, NoiseLevel, MicrostructureNoiseStatistics, NoiseEstimationMethod};
pub use ofi::OrderFlowImbalanceCalculator;
pub use zscore::{ZScoreCalculator, ZScoreConfig, ZScoreResult};