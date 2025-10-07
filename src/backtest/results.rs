#[derive(Debug, Clone)]
pub struct BacktestResults {
    pub total_pnl: f64,
    pub trade_count: u32,
    pub win_count: u32,
}

impl BacktestResults {
    pub fn new() -> Self {
        Self {
            total_pnl: 0.0,
            trade_count: 0,
            win_count: 0,
        }
    }
}