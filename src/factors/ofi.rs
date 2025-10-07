use crate::data::factor::FactorData;
use crate::data::market::{DataType, MarketData};
use crate::factors::FactorCalculator;
use crate::infrastructure::error::{HftError, HftResult};
use async_trait::async_trait;
use chrono::Utc;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// Order Flow Imbalance (OFI) Calculator
/// 
/// OFI measures the imbalance between buy and sell order flows over a time window.
/// A positive OFI indicates more buying pressure, while negative indicates selling pressure.
#[derive(Debug)]
pub struct OrderFlowImbalanceCalculator {
    /// Name of this factor
    name: String,
    
    /// Time window for OFI calculation (in milliseconds)
    window_ms: u64,
    
    /// Trade data buffer for each symbol
    trade_buffers: HashMap<String, VecDeque<TradeRecord>>,
    
    /// Order book data for each symbol (for calculating mid price)
    order_books: HashMap<String, OrderBookSnapshot>,
    
    /// Minimum number of trades required for calculation
    min_trades: usize,
}

#[derive(Debug, Clone)]
struct TradeRecord {
    timestamp: Instant,
    price: f64,
    quantity: f64,
    is_buyer_maker: bool,
    mid_price: f64,
}

#[derive(Debug, Clone)]
struct OrderBookSnapshot {
    mid_price: f64,
}

impl OrderFlowImbalanceCalculator {
    /// Create a new OFI calculator
    pub fn new(window_ms: u64, min_trades: usize) -> Self {
        Self {
            name: "order_flow_imbalance".to_string(),
            window_ms,
            trade_buffers: HashMap::new(),
            order_books: HashMap::new(),
            min_trades,
        }
    }
    
    /// Update order book snapshot for a symbol
    fn update_order_book(&mut self, symbol: &str, market_data: &MarketData) {
        if !market_data.bids.is_empty() && !market_data.asks.is_empty() {
            let best_bid = market_data.bids[0].price;
            let best_ask = market_data.asks[0].price;
            let mid_price = (best_bid + best_ask) / 2.0;
            
            self.order_books.insert(symbol.to_string(), OrderBookSnapshot {
                mid_price,
            });
        }
    }
    
    /// Add a trade record to the buffer
    fn add_trade(&mut self, symbol: &str, market_data: &MarketData) -> HftResult<()> {
        let mid_price = self.order_books
            .get(symbol)
            .map(|ob| ob.mid_price)
            .unwrap_or(market_data.price.unwrap_or(0.0));
            
        let trade_record = TradeRecord {
            timestamp: Instant::now(),
            price: market_data.price.ok_or_else(|| HftError::Parse("Missing trade price".to_string()))?,
            quantity: market_data.quantity.ok_or_else(|| HftError::Parse("Missing trade quantity".to_string()))?,
            is_buyer_maker: market_data.is_buyer_maker.unwrap_or(false),
            mid_price,
        };
        
        let buffer = self.trade_buffers.entry(symbol.to_string()).or_insert_with(VecDeque::new);
        buffer.push_back(trade_record);
        
        // Clean old trades outside the window
        let cutoff_time = Instant::now() - Duration::from_millis(self.window_ms);
        while let Some(front) = buffer.front() {
            if front.timestamp < cutoff_time {
                buffer.pop_front();
            } else {
                break;
            }
        }
        
        Ok(())
    }
    
    /// Calculate OFI from trade buffer
    fn calculate_ofi(&self, symbol: &str) -> Option<f64> {
        let buffer = self.trade_buffers.get(symbol)?;
        
        if buffer.len() < self.min_trades {
            return None;
        }
        
        let mut buy_volume = 0.0;
        let mut sell_volume = 0.0;
        
        for trade in buffer {
            // Classify trade as buy or sell based on price relative to mid price
            // and buyer maker flag
            let is_aggressive_buy = if trade.price > trade.mid_price {
                true // Trade above mid price is likely aggressive buy
            } else if trade.price < trade.mid_price {
                false // Trade below mid price is likely aggressive sell
            } else {
                // At mid price, use buyer maker flag (inverted logic)
                !trade.is_buyer_maker
            };
            
            if is_aggressive_buy {
                buy_volume += trade.quantity;
            } else {
                sell_volume += trade.quantity;
            }
        }
        
        // Calculate OFI as the difference between buy and sell volumes
        // Normalized by total volume to get a ratio
        let total_volume = buy_volume + sell_volume;
        if total_volume > 0.0 {
            Some((buy_volume - sell_volume) / total_volume)
        } else {
            Some(0.0)
        }
    }
}

#[async_trait]
impl FactorCalculator for OrderFlowImbalanceCalculator {
    async fn calculate(&mut self, data: &MarketData) -> HftResult<Option<FactorData>> {
        // 添加交易数据到缓冲区
        self.add_trade(&data.symbol, data)?;
        
        // 计算OFI
        if let Some(ofi_value) = self.calculate_ofi(&data.symbol) {
            let factor_data = FactorData::new(
                data.symbol.clone(),
                "ofi".to_string(),
                data.timestamp,
                ofi_value,
                None,
            );
            Ok(Some(factor_data))
        } else {
            Ok(None)
        }
    }
}