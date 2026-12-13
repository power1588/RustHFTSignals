//! TICKET-5: 买卖 VWAP 偏离
//!
//! 短窗口（默认 5s）内：
//!   buy_vwap  = Σ(buy notional)  / Σ(buy qty)
//!   sell_vwap = Σ(sell notional) / Σ(sell qty)
//! 信号 = (buy_vwap − sell_vwap) / denom，denom 默认价差（以价差为单位），
//! 可切中间价（则输出为 bps 量级比例）。
//! 买方以更高价成交、卖方以更低价成交 → 正偏离（上行压力）。
//!
//! 参考：Explainable Patterns in Cryptocurrency Microstructure (2026) 特征库。

use crate::backtest::signal_eval::{GridRow, Signal};

#[derive(Debug, Clone)]
pub struct VwapSpreadCalculator {
    /// 每侧最小成交量（量单位），任一侧不足则无信号
    pub min_volume_per_side: f64,
    /// true=以价差归一；false=以中间价归一
    pub normalize_by_spread: bool,
    /// 价差下限（防零价差）
    pub min_spread: f64,
}

impl Default for VwapSpreadCalculator {
    fn default() -> Self {
        Self { min_volume_per_side: 1e-9, normalize_by_spread: true, min_spread: 1e-9 }
    }
}

impl VwapSpreadCalculator {
    /// 计算偏离；数据不足返回 None
    pub fn deviation(
        &self,
        buy_notional: f64,
        buy_vol: f64,
        sell_notional: f64,
        sell_vol: f64,
        spread: f64,
        mid: f64,
    ) -> Option<f64> {
        if buy_vol < self.min_volume_per_side || sell_vol < self.min_volume_per_side {
            return None;
        }
        let buy_vwap = buy_notional / buy_vol;
        let sell_vwap = sell_notional / sell_vol;
        let denom = if self.normalize_by_spread { spread.max(self.min_spread) } else { mid };
        if denom <= 0.0 {
            return None;
        }
        Some((buy_vwap - sell_vwap) / denom)
    }
}

impl Signal for VwapSpreadCalculator {
    fn name(&self) -> &str {
        "vwap_spread"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        self.deviation(
            row.buy_notional_s, row.buy_vol_s,
            row.sell_notional_s, row.sell_vol_s,
            row.spread, row.mid,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(bn: f64, bv: f64, sn: f64, sv: f64) -> GridRow {
        GridRow {
            buy_notional_s: bn, buy_vol_s: bv,
            sell_notional_s: sn, sell_vol_s: sv,
            spread: 0.2, mid: 100.1,
            ..Default::default()
        }
    }

    #[test]
    fn test_deviation_hand_computed() {
        let c = VwapSpreadCalculator::default();
        // buy_vwap = 100.52/1.0 = 100.52；sell_vwap = 100.30/1.0 = 100.30
        // 偏离 0.22 / 价差 0.2 = 1.1
        let v = c.deviation(100.52, 1.0, 100.30, 1.0, 0.2, 100.1).unwrap();
        assert!((v - 1.1).abs() < 1e-12);
    }

    #[test]
    fn test_mid_normalization() {
        let c = VwapSpreadCalculator { normalize_by_spread: false, ..Default::default() };
        let v = c.deviation(100.52, 1.0, 100.30, 1.0, 0.2, 100.1).unwrap();
        assert!((v - 0.22 / 100.1).abs() < 1e-12);
    }

    #[test]
    fn test_insufficient_volume_and_trait() {
        let mut c = VwapSpreadCalculator::default();
        assert_eq!(c.name(), "vwap_spread");
        // 卖侧无量 → None
        assert_eq!(c.update(&row(100.5, 1.0, 0.0, 0.0)), None);
        // 均值相等 → 0
        assert_eq!(c.update(&row(100.3, 1.0, 100.3, 1.0)), Some(0.0));
    }
}
