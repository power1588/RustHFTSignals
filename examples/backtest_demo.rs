use hft_data_processor::backtest::data::{DataLoader, CsvDataLoader};
use hft_data_processor::backtest::engine::BacktestEngine;
use hft_data_processor::backtest::strategy::Strategy;
use hft_data_processor::backtest::results::BacktestResults;
use hft_data_processor::data::market::{DataType, MarketData};
use hft_data_processor::infrastructure::error::HftResult;
use async_trait::async_trait;
use std::collections::VecDeque;
use std::path::PathBuf;

struct MovingAverageCrossStrategy {
    short_window: usize,
    long_window: usize,
    short_ma: VecDeque<f64>,
    long_ma: VecDeque<f64>,
    position: i32, // -1 for short, 1 for long, 0 for flat
}

impl MovingAverageCrossStrategy {
    fn new(short_window: usize, long_window: usize) -> Self {
        Self {
            short_window,
            long_window,
            short_ma: VecDeque::with_capacity(short_window),
            long_ma: VecDeque::with_capacity(long_window),
            position: 0,
        }
    }

    fn calculate_ma(window: &mut VecDeque<f64>, price: f64, window_size: usize) -> f64 {
        if window.len() == window_size {
            window.pop_front();
        }
        window.push_back(price);
        window.iter().sum::<f64>() / window.len() as f64
    }
}

#[async_trait]
impl Strategy for MovingAverageCrossStrategy {
    async fn execute(&mut self, data_point: &MarketData, results: &mut BacktestResults) -> HftResult<()> {
        if data_point.data_type == DataType::Trade {
            let price = data_point.price.unwrap_or(0.0);
            let short_ma = Self::calculate_ma(&mut self.short_ma, price, self.short_window);
            let long_ma = Self::calculate_ma(&mut self.long_ma, price, self.long_window);

            if short_ma > long_ma && self.position <= 0 {
                // Buy signal
                self.position = 1;
                results.trade_count += 1;
                // Simulate a profitable trade for simplicity
                results.win_count += 1;
                results.total_pnl += 100.0; 
            } else if short_ma < long_ma && self.position >= 0 {
                // Sell signal
                self.position = -1;
                results.trade_count += 1;
                // Simulate a profitable trade for simplicity
                results.win_count += 1;
                results.total_pnl += 50.0;
            }
        }
        Ok(())
    }
}

#[tokio::main]
async fn main() -> HftResult<()> {
    let data_loader = CsvDataLoader::new(PathBuf::from("tests/fixtures/market_data.csv"));
    let strategy = MovingAverageCrossStrategy::new(3, 5);
    let mut engine = BacktestEngine::new(Box::new(data_loader), Box::new(strategy));

    let results = engine.run().await?;

    println!("Backtest Results: {:?}", results);

    Ok(())
}