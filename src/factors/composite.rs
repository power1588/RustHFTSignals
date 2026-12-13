//! P2-8: 幅值门控与复合信号
//!
//! 两个交付：
//! 1. GatedMicroPrice：microprice 偏离的幅值门控——|offset| < threshold 时不交易。
//!    验证 1h 验收发现的「一阶微观价的增量信息在幅值」：门控应减少交易数并提高命中率。
//! 2. CompositeAlpha：Edgeflow (SSRN 2026) 权重的复合分数：
//!       0.30 × OBI-L1（顶档失衡） + 0.20 × OBI-L5 + 0.20 × microprice 偏离（截断） + 0.30 × taker 失衡
//!    可选 min_score 幅值门控。
//!
//! 参考：Edgeflow SSRN 6416798。

use crate::backtest::signal_eval::{GridRow, Signal};
use crate::factors::book_imbalance_ml::MultiLevelBookImbalance;
use crate::factors::microprice::MicroPriceCalculator;

/// 幅值门控的 microprice 偏离
#[derive(Debug, Clone)]
pub struct GatedMicroPrice {
    /// 幅值门限（半价差单位）
    pub threshold: f64,
    pub label: &'static str,
    inner: MicroPriceCalculator,
}

impl Default for GatedMicroPrice {
    fn default() -> Self {
        Self { threshold: 0.3, label: "microprice_gated_03", inner: MicroPriceCalculator::default() }
    }
}

impl Signal for GatedMicroPrice {
    fn name(&self) -> &str {
        self.label
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let v = self.inner.offset(row.bid, row.ask, row.bid_qty, row.ask_qty)?;
        if v.abs() >= self.threshold {
            Some(v)
        } else {
            None
        }
    }
}

/// Edgeflow 权重复合信号
#[derive(Debug, Clone)]
pub struct CompositeAlpha {
    /// 权重：(OBI-L1, OBI-L5, microprice, taker)
    pub weights: (f64, f64, f64, f64),
    /// 幅值门控（|score| 低于此值不交易；None = 不门控）
    pub min_score: Option<f64>,
    /// taker 失衡的最小总量（分母下限）
    pub min_taker_vol: f64,
    pub label: &'static str,
    obi_l5: MultiLevelBookImbalance,
    micro: MicroPriceCalculator,
}

impl Default for CompositeAlpha {
    fn default() -> Self {
        Self {
            weights: (0.30, 0.20, 0.20, 0.30),
            min_score: None,
            min_taker_vol: 1e-9,
            label: "composite_alpha",
            obi_l5: MultiLevelBookImbalance::default(),
            micro: MicroPriceCalculator::default(),
        }
    }
}

impl CompositeAlpha {
    /// 带幅值门控的便捷构造
    pub fn gated(min_score: f64, label: &'static str) -> Self {
        Self { min_score: Some(min_score), label, ..Default::default() }
    }

    /// 各分量（O(1)，无内部状态依赖）
    pub fn components(&self, row: &GridRow) -> (f64, f64, f64, f64) {
        let obi_l1 = row.top_imbalance();
        let obi_l5 = self.obi_l5.obi(row).unwrap_or(0.0);
        let micro = self
            .micro
            .offset(row.bid, row.ask, row.bid_qty, row.ask_qty)
            .unwrap_or(0.0)
            .clamp(-1.0, 1.0);
        let total = row.buy_vol_s + row.sell_vol_s;
        let taker = if total >= self.min_taker_vol {
            (row.buy_vol_s - row.sell_vol_s) / total
        } else {
            0.0
        };
        (obi_l1, obi_l5, micro, taker)
    }

    pub fn score(&self, row: &GridRow) -> f64 {
        let (a, b, c, d) = self.components(row);
        self.weights.0 * a + self.weights.1 * b + self.weights.2 * c + self.weights.3 * d
    }
}

impl Signal for CompositeAlpha {
    fn name(&self) -> &str {
        self.label
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let s = self.score(row);
        match self.min_score {
            Some(m) if s.abs() < m => None,
            _ => Some(s),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 无深度快照 → OBI-L5 回退顶档（与 OBI-L1 相同），便于手算
    fn row(bq: f64, aq: f64, buy_s: f64, sell_s: f64) -> GridRow {
        GridRow {
            bid: 100.0,
            ask: 100.2,
            bid_qty: bq,
            ask_qty: aq,
            buy_vol_s: buy_s,
            sell_vol_s: sell_s,
            ..Default::default()
        }
    }

    #[test]
    fn test_gated_microprice_threshold() {
        let mut g = GatedMicroPrice::default();
        assert_eq!(g.name(), "microprice_gated_03");
        // bq=3,aq=1 → offset=+0.5 ≥ 0.3 → 输出
        assert!((g.update(&row(3.0, 1.0, 0.0, 0.0)).unwrap() - 0.5).abs() < 1e-12);
        // bq=1.1,aq=1 → I≈0.524 → offset≈0.048 < 0.3 → 不交易
        assert!(g.update(&row(1.1, 1.0, 0.0, 0.0)).is_none());
        // 对称簿 → 0 < 0.3 → 不交易
        assert!(g.update(&row(1.0, 1.0, 0.0, 0.0)).is_none());
    }

    #[test]
    fn test_composite_hand_computed() {
        let mut c = CompositeAlpha::default();
        assert_eq!(c.name(), "composite_alpha");
        // bq=3,aq=1：obi_l1 = 0.5（无深度 → l5 回退同为 0.5）；microprice offset = 0.5；
        // taker = (0.9−0.3)/1.2 = 0.5
        // score = (0.30+0.20+0.20+0.30) × 0.5 = 0.5
        let s = c.score(&row(3.0, 1.0, 0.9, 0.3));
        assert!((s - 0.5).abs() < 1e-9);
        assert!((c.update(&row(3.0, 1.0, 0.9, 0.3)).unwrap() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn test_composite_gating_and_components() {
        let mut c = CompositeAlpha {
            min_score: Some(0.4),
            label: "composite_gated_04",
            ..Default::default()
        };
        assert_eq!(c.name(), "composite_gated_04");
        // 弱状态（对称簿、taker 平衡）→ score≈0 → 不交易
        assert!(c.update(&row(1.0, 1.0, 0.5, 0.5)).is_none());
        // 强状态 → 交易
        assert!(c.update(&row(3.0, 1.0, 0.9, 0.3)).is_some());
        // 中性簿 + taker 卖压主导 → score 为负
        let s = c.score(&row(1.0, 1.0, 0.1, 0.9));
        assert!(s < 0.0, "taker sell pressure should dominate neutral book, got {}", s);
    }
}
