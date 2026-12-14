//! T3-3: Hawkes 自激发流失衡（buy/sell arrival self-excitation asymmetry）
//!
//! Hawkes 过程的一阶核近似：买卖到达各维护指数衰减记忆核
//!   K_buy(t)  = K_buy(t−Δ)·e^{−Δ/τ} + buys(t)
//!   K_sell(t) = K_sell(t−Δ)·e^{−Δ/τ} + sells(t)
//! 信号 = (K_buy − K_sell) / (K_buy + K_sell) ∈ (−1, 1)
//! 正值 = 主动买到达呈簇发（拆单级联/攻击性流聚集）。
//!
//! 文献：Hawkes (1971) 谱系；微观结构应用中买卖簇发不对称是短周期方向信号。
//! 粒度说明：按 250ms 网格聚合近似逐事件核（窗口尺度秒级，网格量化无损）；
//! 完整 MLE 分支比估计（n* = α/β）留后续，本实现为固定 τ 的一阶核。

use crate::backtest::signal_eval::{GridRow, Signal};

#[derive(Debug, Clone)]
pub struct HawkesFlowImbalance {
    /// 指数核时间常数（毫秒）
    pub tau_ms: f64,
    /// 分母下限（防冷启动零除）
    pub min_intensity: f64,
    k_buy: f64,
    k_sell: f64,
    last_ts: Option<i64>,
}

impl Default for HawkesFlowImbalance {
    fn default() -> Self {
        Self { tau_ms: 2000.0, min_intensity: 1e-9, k_buy: 0.0, k_sell: 0.0, last_ts: None }
    }
}

impl HawkesFlowImbalance {
    /// 当前总激发强度（门控用）
    pub fn intensity(&self) -> f64 {
        self.k_buy + self.k_sell
    }
}

impl Signal for HawkesFlowImbalance {
    fn name(&self) -> &str {
        "hawkes_flow"
    }
    fn update(&mut self, row: &GridRow) -> Option<f64> {
        let dt = match self.last_ts {
            None => {
                self.last_ts = Some(row.ts);
                0.0 // 首行只建基线（不衰减）
            }
            Some(t) => {
                self.last_ts = Some(row.ts);
                (row.ts - t) as f64
            }
        };
        let decay = (-dt / self.tau_ms).exp();
        self.k_buy = self.k_buy * decay + row.buys_last_step as f64;
        self.k_sell = self.k_sell * decay + row.sells_last_step as f64;
        let total = self.k_buy + self.k_sell;
        if total < self.min_intensity {
            return None;
        }
        Some((self.k_buy - self.k_sell) / total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ts: i64, buys: u64, sells: u64) -> GridRow {
        GridRow { ts, buys_last_step: buys, sells_last_step: sells, ..Default::default() }
    }

    #[test]
    fn test_no_decay_buy_burst() {
        // τ = ∞：decay = e^0 = 1 精确（避免有限 τ 的浮点残差）
        let mut c = HawkesFlowImbalance { tau_ms: f64::INFINITY, ..Default::default() };
        assert_eq!(c.name(), "hawkes_flow");
        // τ 极大（无衰减）：买 3 卖 1 → (3−1)/(3+1) = 0.5
        let v = c.update(&row(0, 3, 1)).unwrap();
        assert!((v - 0.5).abs() < 1e-12);
        // 卖侧簇发 +4：买 3 卖 5 → −0.25
        let v2 = c.update(&row(250, 0, 4)).unwrap();
        assert!((v2 + 0.25).abs() < 1e-12);
        assert!((c.intensity() - 8.0).abs() < 1e-9);
    }

    #[test]
    fn test_exponential_decay_hand_computed() {
        let mut c = HawkesFlowImbalance { tau_ms: 1000.0, ..Default::default() };
        // 首行：买 1
        c.update(&row(0, 1, 0));
        // 下一行 dt=1000ms：K_buy = 1·e^−1 ≈ 0.3679 再加买 2；卖 0 → 全买 = +1
        let v = c.update(&row(1000, 2, 0)).unwrap();
        assert!((v - 1.0).abs() < 1e-12);
        assert!((c.intensity() - (std::f64::consts::E.recip() + 2.0)).abs() < 1e-12);
        // 再过 1000ms 无到达：核衰减但总量 > 0 仍有值
        let v2 = c.update(&row(2000, 0, 0));
        assert!(v2.unwrap() > 0.99); // 仍全买
        // 长时间无到达：核衰减到下限以下 → None
        let mut c2 = HawkesFlowImbalance { tau_ms: 100.0, min_intensity: 0.5, ..Default::default() };
        c2.update(&row(0, 1, 0));
        assert!(c2.update(&row(10000, 0, 0)).is_none());
    }

    #[test]
    fn test_cold_start_none_and_sign() {
        let mut c = HawkesFlowImbalance { min_intensity: 1.0, ..Default::default() };
        // 首行建基线后总量 0 → None
        assert!(c.update(&row(0, 0, 0)).is_none());
        // 卖侧簇发 → 负
        let v = c.update(&row(250, 0, 3)).unwrap();
        assert!(v < -0.99);
    }
}
