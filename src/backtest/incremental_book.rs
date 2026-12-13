//! P2-5: 增量订单簿（diff depth 流自维护本地簿）
//!
//! Binance spot diff depth 协议（depthUpdate 事件带 U/u 序号）：
//! - 以快照（含 lastUpdateId）为基线：apply_snapshot 重置簿
//! - 后续 diff 按 Binance 规则应用：
//!   * u <= last_update_id → 陈旧，丢弃
//!   * 未同步时：U <= last_update_id+1 <= u 的事件开始同步应用
//!   * 已同步后 U > last_update_id+1 → 断档（丢事件/断线），簿标记未同步，等下一张快照重置
//! - 每档 (p, q)：q == 0 删除该档，否则覆盖数量
//!
//! 验收：examples/book_reconcile.rs 用真实采集的 depth20 快照对账。

use std::cmp::Ordering;
use std::collections::BTreeMap;

/// f64 价格键（BTreeMap 用；入簿前已验证有限、无 NaN）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PriceKey(pub f64);
impl Eq for PriceKey {}
impl PartialOrd for PriceKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PriceKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.partial_cmp(&other.0).unwrap_or(Ordering::Equal)
    }
}

/// diff 应用结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyResult {
    Applied,
    DroppedStale,
    WaitingSync,
    GapDetected,
}

/// 增量订单簿
#[derive(Debug, Clone, Default)]
pub struct IncrementalBook {
    bids: BTreeMap<PriceKey, f64>,
    asks: BTreeMap<PriceKey, f64>,
    last_update_id: u64,
    synced: bool,
    pub applied: u64,
    pub dropped_stale: u64,
    pub gaps: u64,
}

impl IncrementalBook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_synced(&self) -> bool {
        self.synced
    }

    pub fn last_update_id(&self) -> u64 {
        self.last_update_id
    }

    /// 快照重置（快照是权威状态）
    pub fn apply_snapshot(
        &mut self,
        last_update_id: u64,
        bids: &[(f64, f64)],
        asks: &[(f64, f64)],
    ) {
        self.bids.clear();
        self.asks.clear();
        for (p, q) in bids {
            if *q > 0.0 {
                self.bids.insert(PriceKey(*p), *q);
            }
        }
        for (p, q) in asks {
            if *q > 0.0 {
                self.asks.insert(PriceKey(*p), *q);
            }
        }
        self.last_update_id = last_update_id;
        self.synced = true;
    }

    /// 应用一条 diff（depthUpdate）
    pub fn apply_diff(
        &mut self,
        first_update_id: u64,
        final_update_id: u64,
        bids: &[(f64, f64)],
        asks: &[(f64, f64)],
    ) -> ApplyResult {
        if final_update_id <= self.last_update_id {
            self.dropped_stale += 1;
            return ApplyResult::DroppedStale;
        }
        if !self.synced {
            // 引导：事件须覆盖 last_update_id+1
            if first_update_id > self.last_update_id + 1 {
                return ApplyResult::WaitingSync;
            }
            self.synced = true;
        } else if first_update_id > self.last_update_id + 1 {
            // 断档
            self.synced = false;
            self.gaps += 1;
            return ApplyResult::GapDetected;
        }
        let side = |map: &mut BTreeMap<PriceKey, f64>, levels: &[(f64, f64)]| {
            for (p, q) in levels {
                if *q > 0.0 {
                    map.insert(PriceKey(*p), *q);
                } else {
                    map.remove(&PriceKey(*p));
                }
            }
        };
        side(&mut self.bids, bids);
        side(&mut self.asks, asks);
        self.last_update_id = final_update_id;
        self.applied += 1;
        ApplyResult::Applied
    }

    /// 买方前 n 档（价格降序）
    pub fn top_bids(&self, n: usize) -> Vec<(f64, f64)> {
        self.bids.iter().rev().take(n).map(|(p, q)| (p.0, *q)).collect()
    }

    /// 卖方前 n 档（价格升序）
    pub fn top_asks(&self, n: usize) -> Vec<(f64, f64)> {
        self.asks.iter().take(n).map(|(p, q)| (p.0, *q)).collect()
    }

    /// 前 m 档总量（深度失衡等信号用）
    pub fn depth_qty(&self, side: Side, m: usize) -> f64 {
        match side {
            Side::Bid => self.bids.iter().rev().take(m).map(|(_, q)| *q).sum(),
            Side::Ask => self.asks.iter().take(m).map(|(_, q)| *q).sum(),
        }
    }

    /// 快照合并（WS-only 采集的补洞方案）：
    /// 在 id 精确落点（last_update_id == 快照 lastUpdateId）用快照校正前 20 档区域，
    /// 删除「价格优于快照最深层但不在快照中」的档（WS 引导看不到的灰尘档由此清除），
    /// 保留深于快照截断价的档（diff 知识）。返回是否合并（仅精确落点合并）。
    pub fn merge_snapshot_top(
        &mut self,
        last_update_id: u64,
        snap_bids: &[(f64, f64)],
        snap_asks: &[(f64, f64)],
    ) -> bool {
        if !self.synced || last_update_id != self.last_update_id {
            return false;
        }
        let merge_side = |map: &mut BTreeMap<PriceKey, f64>, snap: &[(f64, f64)], is_bid: bool| {
            if snap.is_empty() {
                return;
            }
            // 截断价：bids 取快照最低价，asks 取快照最高价
            let cut = if is_bid {
                snap.iter().map(|(p, _)| *p).fold(f64::INFINITY, f64::min)
            } else {
                snap.iter().map(|(p, _)| *p).fold(f64::NEG_INFINITY, f64::max)
            };
            let in_snap = |p: &PriceKey| snap.iter().any(|(sp, _)| (sp - p.0).abs() < 1e-9);
            let better = |p: &PriceKey| if is_bid { p.0 > cut } else { p.0 < cut };
            // 优于截断价且不在快照中的档 = 快照证明其不存在 → 删除
            let stale: Vec<PriceKey> = map
                .keys()
                .filter(|p| better(p) && !in_snap(p))
                .copied()
                .collect();
            for k in stale {
                map.remove(&k);
            }
            // 快照档覆盖
            for (p, q) in snap {
                if *q > 0.0 {
                    map.insert(PriceKey(*p), *q);
                } else {
                    map.remove(&PriceKey(*p));
                }
            }
        };
        merge_side(&mut self.bids, snap_bids, true);
        merge_side(&mut self.asks, snap_asks, false);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Bid,
    Ask,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_snapshot_and_diff_updates() {
        let mut b = IncrementalBook::new();
        b.apply_snapshot(
            100,
            &[(100.0, 2.0), (99.9, 1.0)],
            &[(100.2, 1.0), (100.3, 3.0)],
        );
        // diff：bid 顶档 2.0→2.5，新增 99.8 档，ask 100.3 撤单（q=0）
        let r = b.apply_diff(
            101,
            105,
            &[(100.0, 2.5), (99.8, 0.7)],
            &[(100.3, 0.0)],
        );
        assert_eq!(r, ApplyResult::Applied);
        assert_eq!(b.top_bids(3), vec![(100.0, 2.5), (99.9, 1.0), (99.8, 0.7)]);
        assert_eq!(b.top_asks(2), vec![(100.2, 1.0)]);
        assert_eq!(b.last_update_id(), 105);
        assert!(b.is_synced());
    }

    #[test]
    fn test_stale_drop() {
        let mut b = IncrementalBook::new();
        b.apply_snapshot(100, &[(100.0, 1.0)], &[(100.1, 1.0)]);
        // u=99 <= last=100 → 陈旧
        assert_eq!(b.apply_diff(90, 99, &[(100.0, 5.0)], &[]), ApplyResult::DroppedStale);
        assert_eq!(b.top_bids(1), vec![(100.0, 1.0)]);
    }

    #[test]
    fn test_bootstrap_requires_covering_event() {
        let mut b = IncrementalBook::new();
        b.apply_snapshot(100, &[(100.0, 1.0)], &[(100.1, 1.0)]);
        // U=103 > 101：快照后首条即超前 = 丢事件 → 断档，等新快照
        assert_eq!(b.apply_diff(103, 110, &[(100.0, 2.0)], &[]), ApplyResult::GapDetected);
        assert!(!b.is_synced());
        assert_eq!(b.top_bids(1), vec![(100.0, 1.0)]);
        // 断档后未同步状态：后续事件等待；覆盖 101 的事件才重新同步
        assert_eq!(b.apply_diff(113, 120, &[(100.0, 9.0)], &[]), ApplyResult::WaitingSync);
        assert_eq!(b.apply_diff(95, 110, &[(100.0, 2.0)], &[]), ApplyResult::Applied);
        assert_eq!(b.top_bids(1), vec![(100.0, 2.0)]);
    }

    #[test]
    fn test_gap_marks_unsynced() {
        let mut b = IncrementalBook::new();
        b.apply_snapshot(100, &[(100.0, 1.0)], &[(100.1, 1.0)]);
        assert_eq!(b.apply_diff(101, 105, &[(100.0, 2.0)], &[]), ApplyResult::Applied);
        // 断档：U=108 > 106
        assert_eq!(b.apply_diff(108, 112, &[(100.0, 9.0)], &[]), ApplyResult::GapDetected);
        assert!(!b.is_synced());
        assert_eq!(b.gaps, 1);
        // 后续事件继续等待，直到新快照
        assert_eq!(b.apply_diff(113, 120, &[(100.0, 9.0)], &[]), ApplyResult::WaitingSync);
        b.apply_snapshot(120, &[(100.5, 3.0)], &[(100.6, 3.0)]);
        assert!(b.is_synced());
        assert_eq!(b.top_bids(1), vec![(100.5, 3.0)]);
    }

    #[test]
    fn test_depth_qty() {
        let mut b = IncrementalBook::new();
        b.apply_snapshot(
            100,
            &[(100.0, 2.0), (99.9, 1.0), (99.8, 0.5)],
            &[(100.2, 1.0), (100.3, 3.0)],
        );
        assert!((b.depth_qty(Side::Bid, 2) - 3.0).abs() < 1e-12);
        assert!((b.depth_qty(Side::Ask, 5) - 4.0).abs() < 1e-12);
    }

    #[test]
    fn test_merge_snapshot_top_clears_unknown_dust() {
        // 场景：簿里有从未出现在快照的灰尘档（如 WS 引导看不到的深层），id 精确落点合并后清除
        let mut b = IncrementalBook::new();
        b.apply_snapshot(
            100,
            &[(100.0, 1.0), (99.9, 1.0), (99.8, 1.0), (99.7, 1.0), (99.6, 1.0)],
            &[(100.1, 1.0), (100.2, 1.0)],
        );
        // diff 引入一档灰尘（真实簿里很快消失，但后续快照没它的位置）
        b.apply_diff(101, 110, &[(99.75, 0.0002)], &[]);
        // 快照（id=110）：前 5 档没有 99.75，深层出现 99.55
        let snap_bids = vec![
            (100.0, 1.0), (99.9, 1.0), (99.8, 1.0), (99.7, 1.0), (99.6, 1.0),
        ];
        // 先推进 id 到 110（应用一条空 diff）——上面 diff 已到 110
        assert!(b.merge_snapshot_top(110, &snap_bids, &[(100.1, 1.0), (100.2, 1.0)]));
        // 99.75 价格优于快照最深层 99.6 且不在快照 → 被清除
        assert!(!b.top_bids(10).iter().any(|(p, _)| (*p - 99.75).abs() < 1e-9));
        assert_eq!(b.top_bids(2), vec![(100.0, 1.0), (99.9, 1.0)]);
        // id 不匹配 → 拒绝合并
        assert!(!b.merge_snapshot_top(999, &snap_bids, &[(100.1, 1.0)]));
    }
}
