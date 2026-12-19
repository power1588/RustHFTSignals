pub mod ofi;
pub mod zscore;
pub mod corrected_ofi;
pub mod vpin;
pub mod price_impact;
pub mod liquidity;
pub mod order_book_slope;
pub mod order_book_imbalance;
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

pub mod momentum;
pub mod large_order;

// 信号库 v2（TICKET-2~7，feat/signal-library-v2）
pub mod microprice;
pub mod book_imbalance_ml;
pub mod taker_imbalance;
pub mod vwap_spread;
pub mod spread_state;
pub mod trade_intensity;

// 阶段二第一批（P2-1~4）
pub mod update_imbalance;
pub mod queue_race;
pub mod trade_sign_acf;
pub mod rv_jump;

// 阶段二第二批（P2-6/7）
pub mod mlofi;
pub mod passive_withdrawal;

// 阶段二第三批（P2-8）
pub mod composite;

// T3（因子投研）
pub mod hawkes;

// A2（SPEC_MAKER_V2）：网格级 VPIN（事件级动态桶实现见 vpin.rs）
pub mod vpin_grid;

// C1（Aperiodic 论文精炼）：成交游程失衡
pub mod trade_run;

// C2（Aperiodic 论文精炼）：簿时间平均反号变体（慢 EMA）
pub mod book_slow_ema;

// C4（Aperiodic 论文精炼，价格冲击组）：Kyle λ 代理 / Amihud / 大单反转 / 冲击不对称
pub mod impact_signals;

// C5（SPEC_MAKER_V2）：永续衍生品因子骨架（OI/基差/资金费/强平流）
pub mod deriv_signals;

// 重新导出主要类型
pub use ofi::OrderFlowImbalanceCalculator;
pub use corrected_ofi::CorrectedOFICalculator;
pub use vpin::{VPINCalculator, ToxicityLevel, VPINStatistics};
pub use price_impact::{PriceImpactCalculator, PriceImpactStatistics};
pub use liquidity::{LiquidityCalculator, LiquidityLevel, LiquidityStatistics};
pub use order_book_slope::{OrderBookSlopeCalculator, SlopeLevel, OrderBookSlopeStatistics};
pub use microstructure_noise::{MicrostructureNoiseCalculator, NoiseLevel, MicrostructureNoiseStatistics};
pub use order_book_imbalance::{
    OrderBookImbalanceCalculator, ImbalanceMetrics, ImbalanceLevel, 
    OrderBookImbalanceStatistics, ImbalanceSnapshot
};
pub use momentum::{MomentumCalculator, MomentumLevel, MomentumMetrics, MomentumStatistics};
pub use large_order::{LargeOrderCalculator, LargeOrderLevel, LargeOrderMetrics, LargeOrderStatistics, OrderType};
pub use zscore::{ZScoreCalculator, ZScoreConfig};
pub use microprice::MicroPriceCalculator;
pub use book_imbalance_ml::MultiLevelBookImbalance;
pub use taker_imbalance::TakerImbalanceCalculator;
pub use vwap_spread::VwapSpreadCalculator;
pub use spread_state::SpreadStateCalculator;
pub use trade_intensity::TradeIntensityCalculator;
pub use update_imbalance::BookUpdateImbalance;
pub use queue_race::QueueRaceProbability;
pub use trade_sign_acf::TradeSignAutocorrelation;
pub use rv_jump::RealizedVolJump;
pub use mlofi::MultiLevelOfi;
pub use passive_withdrawal::NetPassiveWithdrawal;
pub use composite::{CompositeAlpha, GatedMicroPrice};
pub use hawkes::HawkesFlowImbalance;
pub use vpin_grid::VpinFlow;
pub use trade_run::TradeRunImbalance;
pub use book_slow_ema::BookSlowEma;
pub use impact_signals::{AmihudIlliquidity, ImpactAsymmetry, KyleLambdaProxy, LargeTradeReversal};
pub use deriv_signals::{BasisTracker, FundingZ, LiqFlow, OiTracker};