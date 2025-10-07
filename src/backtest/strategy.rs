use crate::data::market::MarketData;
use crate::backtest::results::BacktestResults;
use crate::infrastructure::error::HftResult;
use async_trait::async_trait;

#[async_trait]
pub trait Strategy {
    async fn execute(&mut self, data_point: &MarketData, results: &mut BacktestResults) -> HftResult<()>;
}