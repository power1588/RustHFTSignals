//! C5（SPEC_MAKER_V2）：永续衍生品因子骨架。
//!
//! 数据源（futures 录制 jsonl 行）：
//! - `<sym>@markPrice@1s`：{p: 标记价, i: 指数价, r: 资金费率}
//! - `<sym>@openInterest`：{openInterest: 持仓量}（60s 轮询）
//! - `!forceOrder@arr`：{o:{S: 方向, z: 已成交量}}（全市场强平）
//!
//! 因子（全部后向滚动、无前视）：
//! - OiTracker：OI 水平 z（oi_z）+ 5min 变化 z（oi_dz）
//! - BasisTracker：基差 (mark−index)/index（bp）的滚动 z（basis_z）
//! - FundingZ：资金费率滚动 z（funding_z）
//! - LiqFlow：强平流失衡（多头爆仓为正）+ 尖峰标记（liq_flow / liq_spike）
//!
//! 注意：这些因子不依赖 GridRow（独立事件时间线），走 examples/deriv_factors
//! 的面板富集路径；实时化时的接入点见 SPEC_MAKER_V2。

use std::collections::VecDeque;

fn roll_z(samples: &VecDeque<(i64, f64)>) -> Option<f64> {
    if samples.len() < 20 {
        return None;
    }
    let n = samples.len() as f64;
    let m = samples.iter().map(|s| s.1).sum::<f64>() / n;
    let var = samples.iter().map(|s| (s.1 - m) * (s.1 - m)).sum::<f64>() / n;
    if var <= 1e-18 {
        return None;
    }
    let last = samples.back().map(|s| s.1).unwrap_or(m);
    Some((last - m) / var.sqrt())
}

/// OI 水平 z + 短窗变化 z
#[derive(Debug, Clone)]
pub struct OiTracker {
    pub win_ms: i64,
    pub change_ms: i64,
    samples: VecDeque<(i64, f64)>,
    last_ts: Option<i64>,
    last_oi: f64,
    pending_change_base: Option<(i64, f64)>,
}

impl Default for OiTracker {
    fn default() -> Self {
        Self { win_ms: 3_600_000, change_ms: 300_000, samples: VecDeque::new(), last_ts: None, last_oi: 0.0, pending_change_base: None }
    }
}

impl OiTracker {
    /// 返回 (oi_z, oi_dz)
    pub fn feed(&mut self, ts: i64, oi: f64) -> (Option<f64>, Option<f64>) {
        if oi <= 0.0 {
            return (roll_z(&self.samples), None);
        }
        // 先用当前基线算变化，再按龄刷新基线（顺序关键：否则 dz 恒 0）
        let dz = self.pending_change_base.map(|b| (oi - b.1) / b.1.max(1e-9));
        if let Some(base) = self.pending_change_base {
            if ts - base.0 >= self.change_ms {
                self.pending_change_base = Some((ts, oi));
            }
        } else {
            self.pending_change_base = Some((ts, oi));
        }
        self.samples.push_back((ts, oi));
        while let Some(f) = self.samples.front() {
            if ts - f.0 > self.win_ms {
                self.samples.pop_front();
            } else {
                break;
            }
        }
        let _ = self.last_ts;
        self.last_oi = oi;
        let z = roll_z(&self.samples);
        (z, dz)
    }
}

/// 基差 (mark−index)/index 的滚动 z
#[derive(Debug, Clone)]
pub struct BasisTracker {
    pub win_ms: i64,
    samples: VecDeque<(i64, f64)>,
}

impl Default for BasisTracker {
    fn default() -> Self {
        Self { win_ms: 3_600_000, samples: VecDeque::new() }
    }
}

impl BasisTracker {
    pub fn feed(&mut self, ts: i64, mark: f64, index: f64) -> Option<f64> {
        if mark <= 0.0 || index <= 0.0 {
            return roll_z(&self.samples);
        }
        let basis_bp = (mark - index) / index * 1e4;
        self.samples.push_back((ts, basis_bp));
        while let Some(f) = self.samples.front() {
            if ts - f.0 > self.win_ms {
                self.samples.pop_front();
            } else {
                break;
            }
        }
        roll_z(&self.samples)
    }
}

/// 资金费率滚动 z
#[derive(Debug, Clone)]
pub struct FundingZ {
    pub win_ms: i64,
    samples: VecDeque<(i64, f64)>,
}

impl Default for FundingZ {
    fn default() -> Self {
        Self { win_ms: 7 * 86_400_000, samples: VecDeque::new() }
    }
}

impl FundingZ {
    pub fn feed(&mut self, ts: i64, rate: f64) -> Option<f64> {
        if !rate.is_finite() {
            return roll_z(&self.samples);
        }
        self.samples.push_back((ts, rate));
        while let Some(f) = self.samples.front() {
            if ts - f.0 > self.win_ms {
                self.samples.pop_front();
            } else {
                break;
            }
        }
        roll_z(&self.samples)
    }
}

/// 强平流失衡：多头爆仓（SELL 强平）为正方向；附尖峰标记
#[derive(Debug, Clone)]
pub struct LiqFlow {
    pub win_ms: i64,
    pub spike_mult: f64,
    events: VecDeque<(i64, f64)>, // (ts, signed_qty)
    totals: VecDeque<(i64, f64)>, // 每事件总量历史（尖峰基线用）
}

impl Default for LiqFlow {
    fn default() -> Self {
        Self { win_ms: 300_000, spike_mult: 5.0, events: VecDeque::new(), totals: VecDeque::new() }
    }
}

impl LiqFlow {
    /// side_sell：true = 多头被强平（订单方向 SELL）
    pub fn feed(&mut self, ts: i64, side_sell: bool, qty: f64) -> (Option<f64>, bool) {
        if qty > 0.0 {
            let signed = if side_sell { qty } else { -qty };
            self.events.push_back((ts, signed));
            self.totals.push_back((ts, qty));
            while let Some(f) = self.events.front() {
                if ts - f.0 > self.win_ms {
                    self.events.pop_front();
                } else {
                    break;
                }
            }
            while self.totals.len() > 1000 {
                self.totals.pop_front();
            }
        }
        let buy: f64 = self.events.iter().filter(|e| e.1 < 0.0).map(|e| -e.1).sum();
        let sell: f64 = self.events.iter().filter(|e| e.1 > 0.0).map(|e| e.1).sum();
        let total = buy + sell;
        let imb = if total > 0.0 { Some((sell - buy) / total) } else { None };
        // 尖峰：本事件量 > 5×滚动中位（近 1000 事件）
        let spike = if qty > 0.0 && self.totals.len() >= 30 {
            let mut v: Vec<f64> = self.totals.iter().map(|t| t.1).collect();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            qty > self.spike_mult * v[v.len() / 2]
        } else {
            false
        };
        (imb, spike)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_oi_level_and_change_z() {
        // 恒定 OI（无方差）→ z None；上升 OI → z 为正、dz 为短窗变化率
        let mut c = OiTracker::default();
        for i in 0..60 {
            let _ = c.feed(i * 60_000, 100.0);
        }
        assert!(c.feed(60 * 60_000, 100.0).0.is_none(), "恒定 OI 无方差 → None");
        let mut c2 = OiTracker { change_ms: 300_000, ..Default::default() };
        for i in 0..120 {
            let _ = c2.feed(i * 60_000, 100.0 + i as f64);
        }
        // 60s 步进 + 300s 基线：dz = (oi_t − oi_{t−5min})/oi_{t−5min} = 5/215
        let (z, dz) = c2.feed(120 * 60_000, 220.0);
        assert!(z.unwrap() > 0.9, "上升趋势末端 z 应为正");
        assert!((dz.unwrap() - 5.0 / 215.0).abs() < 1e-9, "5min 变化 ≈ 5/215，got {:?}", dz);
    }

    #[test]
    fn test_basis_z_positive_when_mark_above_index() {
        let mut c = BasisTracker::default();
        // 前 60 个样本基差 0，后 60 个基差 +5bp → 末端 z 为正
        for i in 0..60 {
            let _ = c.feed(i * 1000, 100.0, 100.0);
        }
        for i in 60..120 {
            let _ = c.feed(i * 1000, 100.005, 100.0);
        }
        let z = c.feed(120_000, 100.005, 100.0).unwrap();
        assert!(z > 0.9, "基差抬升末端 z 应显著为正，got {}", z);
    }

    #[test]
    fn test_funding_z() {
        let mut c = FundingZ::default();
        for i in 0..40 {
            let _ = c.feed(i * 28_800_000, 0.0001);
        }
        let z = c.feed(40 * 28_800_000, 0.0002).unwrap();
        assert!(z > 1.0, "费率抬升 z 应为正");
    }

    #[test]
    fn test_liq_flow_imbalance_and_spike() {
        let mut c = LiqFlow::default();
        // 常规量事件（建中位基线）
        for i in 0..40 {
            let _ = c.feed(i * 1000, true, 1.0);
        }
        // 买向强平事件（量足够大）→ 失衡转负
        let (imb, _) = c.feed(41_000, false, 80.0);
        assert!(imb.unwrap() < 0.0, "买向强平占优 → 失衡为负，got {:?}", imb);
        // 大尖峰
        let (_, spike) = c.feed(42_000, true, 100.0);
        assert!(spike, "100 > 5×中位 → 尖峰");
        // 尖峰后失衡转正
        let (imb2, _) = c.feed(43_000, true, 1.0);
        assert!(imb2.unwrap() > 0.0);
    }

    #[test]
    fn test_liq_first_event_full_imbalance() {
        let mut c = LiqFlow::default();
        // 首个事件：窗口内仅一笔 → 失衡 = ±1
        let (imb, _) = c.feed(0, true, 1.0);
        assert!((imb.unwrap() - 1.0).abs() < 1e-9);
    }
}
