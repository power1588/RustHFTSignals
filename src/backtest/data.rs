use crate::data::market::MarketData;
use crate::infrastructure::error::{HftResult, HftError};
use async_trait::async_trait;
use crate::data::market::DataType;
use serde::Deserialize;
use std::path::PathBuf;
use uuid::Uuid;

/// A trait for loading historical market data for backtesting.
#[async_trait]
pub trait DataLoader {
    /// Loads market data from a specified source.
    async fn load_data(&self) -> HftResult<Vec<MarketData>>;
}

#[derive(Debug, Deserialize)]
struct RawMarketData {
    timestamp: String,
    symbol: String,
    data_type: String,
    price: f64,
    volume: f64,
}

/// A DataLoader for loading data from a CSV file.
pub struct CsvDataLoader {
    file_path: PathBuf,
}

impl CsvDataLoader {
    pub fn new(file_path: PathBuf) -> Self {
        Self { file_path }
    }
}

#[async_trait]
impl DataLoader for CsvDataLoader {
    async fn load_data(&self) -> HftResult<Vec<MarketData>> {
        let mut reader = csv::Reader::from_path(&self.file_path)?;
        let mut market_data = Vec::new();

        for result in reader.deserialize() {
            let raw_record: RawMarketData = result?;
            let timestamp = raw_record
                .timestamp
                .parse()
                .map_err(|e| HftError::Custom(format!("Failed to parse timestamp: {}", e)))?;

            let record = MarketData {
                id: Uuid::new_v4(),
                symbol: raw_record.symbol,
                exchange: "backtest".to_string(),
                timestamp,
                data_type: match raw_record.data_type.as_str() {
                    "Trade" => DataType::Trade,
                    _ => continue, // Or handle other types
                },
                sequence: 0, // Not available in this CSV
                bids: Vec::new(),
                asks: Vec::new(),
                trade_id: None, // Not available in this CSV
                price: Some(raw_record.price),
                quantity: Some(raw_record.volume),
                is_buyer_maker: None, // Not available in this CSV
                open: None,
                high: None,
                low: None,
                close: None,
                volume: None,
                quote_volume: None,
                trades_count: None,
                metadata: std::collections::HashMap::new(),
            };
            market_data.push(record);
        }

        Ok(market_data)
    }
}