//! TICKET-2: 微观价（micro-price）偏离因子
//!
//! Stoikov (2018) 一阶形式（失衡加权中间价）：
//!   I = Qb / (Qb + Qa)
//!   micro = I × Pa + (1 − I) × Pb
//! 信号 = (micro − mid) / (0.5 × spread)，以半价差为单位。
//! 买方队列更厚 → 公平价被拉向卖价 → 正信号（上行压力）。
//! 分母带下限（flooring，防极窄价差爆比）。
//!
//! 参考：Stoikov "The Micro-price" (2018)；Edgeflow SSRN 2026 复合信号权重 0.20。

use crate::backtest::signal_eval::{GridRow, Signal};

#[derive(Debug, Clone)]
pub struct MicroPriceCalculator {
    /// 半价差下限（价格单位），防极窄/零价差除零
    pub min_half_spread: f64,
}

impl Default for MicroPriceCalculator {
    fn default() -> Self {
        Self { min_half_spread: 1e-9 }
    }
}

impl MicroPriceCalculator {
    /// 微观价偏离（以半价差为单位）。无效簿返回 None。
    pub fn offset(&self, bid: f64, ask: f64, bid_qty: f64, ask_qty: f64) -> Option<f64> {
        let total = bid_qty + ask_qty;
        if total <= 0.0 || bid <= 0.0 || ask <= bid {
            return None;
        }
        let i = bid_qty / total;
        let micro = i * ask + (1.0 - i) * bid;
        let mid = (bid + ask) / 2.0;
        let half = ((ask - bid) * 0.5).max(self.min_half_spread);
        Some((micro - mid) / half)
    }

    /// 微观价本身
    pub fn micro_price(&self, bid: f64, ask: f64, bid_qty: f64, ask_qty: f64) -> Option<f64> {
        let total = bid_qty + ask_qty;
        if total <= 0.0 || ask <= bid {
            return None;
        }
        let i = bid_qty / total;
        Some(i * ask + (1.0 - i) * bid)
    }
}

impl Signal for MicroPriceCalculator {
    fn name(&self) -> &str {
        "microprice_offset"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        self.offset(row.bid, row.ask, row.bid_qty, row.ask_qty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(bid: f64, ask: f64, bq: f64, aq: f64) -> GridRow {
        GridRow {
            bid, ask, bid_qty: bq, ask_qty: aq,
            mid: (bid + ask) / 2.0,
            spread: ask - bid,
            ..Default::default()
        }
    }

    #[test]
    fn test_symmetric_book_zero_offset() {
        let c = MicroPriceCalculator::default();
        // 对称簿：micro = mid
        assert_eq!(c.offset(100.0, 100.2, 1.0, 1.0), Some(0.0));
    }

    #[test]
    fn test_bid_heavy_positive_offset() {
        let c = MicroPriceCalculator::default();
        // I = 3/4，micro = 0.75×100.2 + 0.25×100.0 = 100.15，mid = 100.1
        // 偏离 0.05 / 半价差 0.1 = +0.5
        let v = c.offset(100.0, 100.2, 3.0, 1.0).unwrap();
        assert!((v - 0.5).abs() < 1e-12);
        // 微观价本身
        assert!((c.micro_price(100.0, 100.2, 3.0, 1.0).unwrap() - 100.15).abs() < 1e-12);
    }

    #[test]
    fn test_ask_heavy_negative_offset() {
        let c = MicroPriceCalculator::default();
        // I = 1/4 → micro = 100.05，mid 100.1 → −0.05/0.1 = −0.5
        let v = c.offset(100.0, 100.2, 1.0, 3.0).unwrap();
        assert!((v + 0.5).abs() < 1e-12);
    }

    #[test]
    fn test_signal_trait_and_invalid_book() {
        let mut c = MicroPriceCalculator::default();
        assert_eq!(c.name(), "microprice_offset");
        assert_eq!(c.update(&row(100.0, 100.2, 2.0, 2.0)), Some(0.0));
        // 零量 / 交叉簿 / 负价 → None
        assert_eq!(c.update(&row(100.0, 100.2, 0.0, 0.0)), None);
        assert_eq!(c.update(&row(100.2, 100.0, 1.0, 1.0)), None);
    }
}
