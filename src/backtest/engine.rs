use crate::backtest::data::DataLoader;
use crate::backtest::strategy::Strategy;
use crate::backtest::results::BacktestResults;
use crate::infrastructure::error::HftResult;

pub struct BacktestEngine {
    data_loader: Box<dyn DataLoader>,
    strategy: Box<dyn Strategy>,
    results: BacktestResults,
}

impl BacktestEngine {
    pub fn new(data_loader: Box<dyn DataLoader>, strategy: Box<dyn Strategy>) -> Self {
        Self {
            data_loader,
            strategy,
            results: BacktestResults::new(),
        }
    }

    pub async fn run(&mut self) -> HftResult<BacktestResults> {
        let market_data = self.data_loader.load_data().await?;

        for data_point in market_data {
            self.strategy.execute(&data_point, &mut self.results).await?;
        }

        Ok(self.results.clone())
    }
}