use crate::data::factor::FactorData;
use crate::data::signal::{Signal, SignalType};
use crate::infrastructure::error::HftResult;
use crate::signals::SignalGeneratorTrait;
use async_trait::async_trait;
use chrono::Utc;
use std::collections::HashMap;

/// OFI-based signal generator
/// 
/// Generates trading signals based on Order Flow Imbalance (OFI) factor values.
/// Uses configurable thresholds to determine buy/sell signals.
#[derive(Debug)]
pub struct SignalGenerator {
    /// Name of this signal generator
    name: String,
    
    /// Threshold for generating buy signals (OFI > buy_threshold)
    buy_threshold: f64,
    
    /// Threshold for generating sell signals (OFI < sell_threshold)
    sell_threshold: f64,
    
    /// Minimum signal strength (0.0 to 1.0)
    min_strength: f64,
    
    /// Maximum signal strength (0.0 to 1.0)
    max_strength: f64,
}

impl SignalGenerator {
    /// Create a new signal generator
    pub fn new(
        buy_threshold: f64,
        sell_threshold: f64,
        min_strength: f64,
        max_strength: f64,
    ) -> Self {
        Self {
            name: "ofi_signal_generator".to_string(),
            buy_threshold,
            sell_threshold,
            min_strength,
            max_strength,
        }
    }
    
    /// Calculate signal strength based on factor value
    fn calculate_strength(&self, factor_value: f64) -> f64 {
        let abs_value = factor_value.abs();
        let max_threshold = self.buy_threshold.max(self.sell_threshold.abs());
        
        if max_threshold == 0.0 {
            return self.min_strength;
        }
        
        // Normalize the factor value to signal strength
        let normalized = (abs_value / max_threshold).min(1.0);
        
        // Scale to the configured strength range
        self.min_strength + normalized * (self.max_strength - self.min_strength)
    }
}

#[async_trait]
impl SignalGeneratorTrait for SignalGenerator {
    async fn generate(&mut self, factor_data: &FactorData) -> HftResult<Option<Signal>> {
        // Only process OFI factors
        if factor_data.factor_name != "order_flow_imbalance" {
            return Ok(None);
        }
        
        let factor_value = factor_data.value;
        
        // Determine signal type based on thresholds
        let signal_type = if factor_value > self.buy_threshold {
            SignalType::Buy
        } else if factor_value < self.sell_threshold {
            SignalType::Sell
        } else {
            // No signal if within neutral zone
            return Ok(None);
        };
        
        // Calculate signal strength
        let strength = self.calculate_strength(factor_value);
        
        // Create metadata
        let mut metadata = HashMap::new();
        metadata.insert("factor_name".to_string(), factor_data.factor_name.clone());
        metadata.insert("factor_value".to_string(), factor_value.to_string());
        metadata.insert("buy_threshold".to_string(), self.buy_threshold.to_string());
        metadata.insert("sell_threshold".to_string(), self.sell_threshold.to_string());
        
        // Add factor metadata if available
        for (key, value) in &factor_data.metadata {
            metadata.insert(format!("factor_{}", key), value.clone());
        }
        
        Ok(Some(Signal::new(
            factor_data.symbol.clone(),
            signal_type,
            strength,
            Utc::now(),
            Some(metadata),
        )))
    }
    
    fn name(&self) -> &str {
        &self.name
    }
    
    fn reset(&mut self) {
        // No state to reset for this simple generator
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use std::collections::HashMap;
    
    #[tokio::test]
    async fn test_buy_signal_generation() {
        let mut generator = SignalGenerator::new(0.3, -0.3, 0.1, 1.0);
        
        let factor_data = FactorData::new(
            "BTCUSDT".to_string(),
            "order_flow_imbalance".to_string(),
            Utc::now(),
            0.5, // Above buy threshold
            None,
        );
        
        let result = generator.generate(&factor_data).await.unwrap();
        assert!(result.is_some());
        
        let signal = result.unwrap();
        assert_eq!(signal.symbol, "BTCUSDT");
        assert_eq!(signal.signal_type, SignalType::Buy);
        assert!(signal.strength > 0.1);
        assert!(signal.strength <= 1.0);
    }
    
    #[tokio::test]
    async fn test_sell_signal_generation() {
        let mut generator = SignalGenerator::new(0.3, -0.3, 0.1, 1.0);
        
        let factor_data = FactorData::new(
            "BTCUSDT".to_string(),
            "order_flow_imbalance".to_string(),
            Utc::now(),
            -0.5, // Below sell threshold
            None,
        );
        
        let result = generator.generate(&factor_data).await.unwrap();
        assert!(result.is_some());
        
        let signal = result.unwrap();
        assert_eq!(signal.symbol, "BTCUSDT");
        assert_eq!(signal.signal_type, SignalType::Sell);
        assert!(signal.strength > 0.1);
        assert!(signal.strength <= 1.0);
    }
    
    #[tokio::test]
    async fn test_no_signal_in_neutral_zone() {
        let mut generator = SignalGenerator::new(0.3, -0.3, 0.1, 1.0);
        
        let factor_data = FactorData::new(
            "BTCUSDT".to_string(),
            "order_flow_imbalance".to_string(),
            Utc::now(),
            0.1, // Within neutral zone
            None,
        );
        
        let result = generator.generate(&factor_data).await.unwrap();
        assert!(result.is_none());
    }
    
    #[tokio::test]
    async fn test_ignore_non_ofi_factors() {
        let mut generator = SignalGenerator::new(0.3, -0.3, 0.1, 1.0);
        
        let factor_data = FactorData::new(
            "BTCUSDT".to_string(),
            "volatility".to_string(), // Not OFI
            Utc::now(),
            0.5,
            None,
        );
        
        let result = generator.generate(&factor_data).await.unwrap();
        assert!(result.is_none());
    }
    
    #[test]
    fn test_strength_calculation() {
        let generator = SignalGenerator::new(0.3, -0.3, 0.1, 1.0);
        
        // Test at threshold
        let strength = generator.calculate_strength(0.3);
        assert!((strength - 1.0).abs() < 0.001); // Should be max_strength when at threshold
        
        // Test below threshold
        let strength = generator.calculate_strength(0.15); // Half of threshold
        assert!(strength > 0.1);
        assert!(strength < 1.0);
        
        // Test beyond threshold
        let strength = generator.calculate_strength(0.6); // 2x threshold
        assert!((strength - 1.0).abs() < 0.001); // Should be capped at max_strength
    }
}