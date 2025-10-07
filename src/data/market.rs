use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};
use uuid::Uuid;
use std::collections::HashMap;

/// Market data types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataType {
    OrderBook,
    Trade,
    Kline,
}

impl std::fmt::Display for DataType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DataType::OrderBook => write!(f, "orderbook"),
            DataType::Trade => write!(f, "trade"),
            DataType::Kline => write!(f, "kline"),
        }
    }
}

/// Order book level
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderBookLevel {
    pub price: f64,
    pub quantity: f64,
}

/// Market data structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketData {
    pub id: Uuid,
    pub symbol: String,
    pub exchange: String,
    pub timestamp: DateTime<Utc>,
    pub data_type: DataType,
    pub sequence: u64,
    
    // Order book data
    pub bids: Vec<OrderBookLevel>,
    pub asks: Vec<OrderBookLevel>,
    
    // Trade data
    pub trade_id: Option<String>,
    pub price: Option<f64>,
    pub quantity: Option<f64>,
    pub is_buyer_maker: Option<bool>,
    
    // Kline data
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub close: Option<f64>,
    pub volume: Option<f64>,
    pub quote_volume: Option<f64>,
    pub trades_count: Option<u64>,
    
    // Additional metadata
    pub metadata: HashMap<String, serde_json::Value>,
}

impl MarketData {
    /// Create new order book market data
    pub fn new_order_book(
        symbol: String,
        exchange: String,
        bids: Vec<OrderBookLevel>,
        asks: Vec<OrderBookLevel>,
        sequence: u64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            symbol,
            exchange,
            timestamp: Utc::now(),
            data_type: DataType::OrderBook,
            sequence,
            bids,
            asks,
            trade_id: None,
            price: None,
            quantity: None,
            is_buyer_maker: None,
            open: None,
            high: None,
            low: None,
            close: None,
            volume: None,
            quote_volume: None,
            trades_count: None,
            metadata: HashMap::new(),
        }
    }
    
    /// Create new trade market data
    pub fn new_trade(
        symbol: String,
        exchange: String,
        trade_id: String,
        price: f64,
        quantity: f64,
        is_buyer_maker: bool,
        sequence: u64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            symbol,
            exchange,
            timestamp: Utc::now(),
            data_type: DataType::Trade,
            sequence,
            bids: Vec::new(),
            asks: Vec::new(),
            trade_id: Some(trade_id),
            price: Some(price),
            quantity: Some(quantity),
            is_buyer_maker: Some(is_buyer_maker),
            open: None,
            high: None,
            low: None,
            close: None,
            volume: None,
            quote_volume: None,
            trades_count: None,
            metadata: HashMap::new(),
        }
    }
    
    /// Create new kline market data
    pub fn new_kline(
        symbol: String,
        exchange: String,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
        volume: f64,
        quote_volume: f64,
        trades_count: u64,
        sequence: u64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            symbol,
            exchange,
            timestamp: Utc::now(),
            data_type: DataType::Kline,
            sequence,
            bids: Vec::new(),
            asks: Vec::new(),
            trade_id: None,
            price: None,
            quantity: None,
            is_buyer_maker: None,
            open: Some(open),
            high: Some(high),
            low: Some(low),
            close: Some(close),
            volume: Some(volume),
            quote_volume: Some(quote_volume),
            trades_count: Some(trades_count),
            metadata: HashMap::new(),
        }
    }
    
    /// Get best bid price
    pub fn best_bid(&self) -> Option<f64> {
        self.bids.first().map(|level| level.price)
    }
    
    /// Get best ask price
    pub fn best_ask(&self) -> Option<f64> {
        self.asks.first().map(|level| level.price)
    }
    
    /// Get mid price
    pub fn mid_price(&self) -> Option<f64> {
        match (self.best_bid(), self.best_ask()) {
            (Some(bid), Some(ask)) => Some((bid + ask) / 2.0),
            _ => None,
        }
    }
    
    /// Get spread
    pub fn spread(&self) -> Option<f64> {
        match (self.best_bid(), self.best_ask()) {
            (Some(bid), Some(ask)) => Some(ask - bid),
            _ => None,
        }
    }
    
    /// Validate market data
    pub fn validate(&self) -> Result<(), String> {
        // Validate symbol
        if self.symbol.is_empty() {
            return Err("Symbol cannot be empty".to_string());
        }
        
        // Validate exchange
        if self.exchange.is_empty() {
            return Err("Exchange cannot be empty".to_string());
        }
        
        // Validate data type specific fields
        match self.data_type {
            DataType::OrderBook => {
                if self.bids.is_empty() && self.asks.is_empty() {
                    return Err("Order book must have bids or asks".to_string());
                }
                
                // Validate bid prices are in descending order
                for i in 1..self.bids.len() {
                    if self.bids[i].price > self.bids[i-1].price {
                        return Err("Bids must be in descending price order".to_string());
                    }
                }
                
                // Validate ask prices are in ascending order
                for i in 1..self.asks.len() {
                    if self.asks[i].price < self.asks[i-1].price {
                        return Err("Asks must be in ascending price order".to_string());
                    }
                }
            }
            DataType::Trade => {
                if self.price.is_none() || self.quantity.is_none() {
                    return Err("Trade must have price and quantity".to_string());
                }
                
                if self.price.unwrap() <= 0.0 {
                    return Err("Trade price must be positive".to_string());
                }
                
                if self.quantity.unwrap() <= 0.0 {
                    return Err("Trade quantity must be positive".to_string());
                }
            }
            DataType::Kline => {
                if self.open.is_none() || self.high.is_none() || self.low.is_none() || self.close.is_none() {
                    return Err("Kline must have OHLC prices".to_string());
                }
                
                let open = self.open.unwrap();
                let high = self.high.unwrap();
                let low = self.low.unwrap();
                let close = self.close.unwrap();
                
                if open <= 0.0 || high <= 0.0 || low <= 0.0 || close <= 0.0 {
                    return Err("Kline prices must be positive".to_string());
                }
                
                if high < low {
                    return Err("Kline high must be >= low".to_string());
                }
                
                if open < low || open > high {
                    return Err("Kline open must be within high-low range".to_string());
                }
                
                if close < low || close > high {
                    return Err("Kline close must be within high-low range".to_string());
                }
            }
        }
        
        Ok(())
    }
    
    /// Convert to JSON string
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
    
    /// Create from JSON string
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}