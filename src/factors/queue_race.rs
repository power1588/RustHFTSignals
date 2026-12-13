//! P2-2: 队列竞赛概率（queue race probability）
//!
//! Avellaneda-Reed-Stoikov 随机游走模型的一阶近似：
//!   P(up) = (2/π) · arctan(Qb / Qa)
//! 输出为居中的 (2·P(up) − 1) ∈ (−1, 1)：买方队列越厚，价格向上越过卖队列的概率越高。
//! 与顶档失衡同号，但幅值是饱和非线性（厚簿一侧越极端，增益越平缓）。

use crate::backtest::signal_eval::{GridRow, Signal};

#[derive(Debug, Clone)]
pub struct QueueRaceProbability {
    /// 量下限（防除零/极小量噪声）
    pub min_qty: f64,
}

impl Default for QueueRaceProbability {
    fn default() -> Self {
        Self { min_qty: 1e-12 }
    }
}

impl QueueRaceProbability {
    /// P(up)，居中为 2·P − 1
    pub fn centered_prob(&self, bid_qty: f64, ask_qty: f64) -> Option<f64> {
        if bid_qty < self.min_qty || ask_qty < self.min_qty {
            return None;
        }
        let p = 2.0 / std::f64::consts::PI * (bid_qty / ask_qty).atan();
        Some(2.0 * p - 1.0)
    }
}

impl Signal for QueueRaceProbability {
    fn name(&self) -> &str {
        "queue_race_prob"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        self.centered_prob(row.bid_qty, row.ask_qty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(bq: f64, aq: f64) -> GridRow {
        GridRow { bid_qty: bq, ask_qty: aq, ..Default::default() }
    }

    #[test]
    fn test_hand_computed() {
        let c = QueueRaceProbability::default();
        // 对称簿：P = 0.5 → 居中 0
        assert!(c.centered_prob(1.0, 1.0).unwrap().abs() < 1e-12);
        // Qb/Qa = √3 → arctan = π/3 → P = 2/3 → 居中 1/3
        let v = c.centered_prob(3.0_f64.sqrt(), 1.0).unwrap();
        assert!((v - 1.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn test_saturation_and_trait() {
        let mut c = QueueRaceProbability::default();
        assert_eq!(c.name(), "queue_race_prob");
        // 极端厚簿：趋近 +1 但饱和
        let v = c.update(&row(1000.0, 1.0)).unwrap();
        assert!(v > 0.9 && v < 1.0);
        // 量不足 → None
        assert_eq!(c.update(&row(0.0, 1.0)), None);
    }
}
