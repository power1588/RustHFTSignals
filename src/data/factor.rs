use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;
use chrono::{DateTime, Utc};

/// Represents the calculated value of a single factor at a specific time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactorData {
    /// Unique identifier for this factor data point.
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,

    /// The symbol this factor is calculated for (e.g., "BTCUSDT").
    pub symbol: String,

    /// The name of the factor (e.g., "order_flow_imbalance").
    pub factor_name: String,

    /// The timestamp when the factor was calculated.
    pub timestamp: DateTime<Utc>,

    /// The calculated value of the factor.
    /// Using f64 for flexibility, but can be a more specific type.
    pub value: f64,

    /// Optional metadata for additional context.
    /// For example, it could store the time window used for calculation.
    #[serde(default)]
    pub metadata: HashMap<String, String>,
}

impl FactorData {
    /// Creates a new `FactorData` instance.
    pub fn new(
        symbol: String,
        factor_name: String,
        timestamp: DateTime<Utc>,
        value: f64,
        metadata: Option<HashMap<String, String>>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            symbol,
            factor_name,
            timestamp,
            value,
            metadata: metadata.unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn test_new_factor_data() {
        let symbol = "BTCUSDT".to_string();
        let factor_name = "test_factor".to_string();
        let now = Utc::now();
        let value = 0.75;

        let factor_data = FactorData::new(symbol.clone(), factor_name.clone(), now, value, None);

        assert_eq!(factor_data.symbol, symbol);
        assert_eq!(factor_data.factor_name, factor_name);
        assert_eq!(factor_data.timestamp, now);
        assert_eq!(factor_data.value, value);
        assert!(factor_data.metadata.is_empty());
    }

    #[test]
    fn test_factor_data_with_metadata() {
        let mut metadata = HashMap::new();
        metadata.insert("window_size".to_string(), "100ms".to_string());

        let factor_data = FactorData::new(
            "ETHUSDT".to_string(),
            "volatility".to_string(),
            Utc::now(),
            1.23,
            Some(metadata.clone()),
        );

        assert_eq!(factor_data.metadata.get("window_size"), Some(&"100ms".to_string()));
    }

    #[test]
    fn test_factor_data_serialization_deserialization() {
        let factor_data = FactorData::new(
            "BTCUSDT".to_string(),
            "ofi".to_string(),
            Utc::now(),
            -10.5,
            None,
        );

        let serialized = serde_json::to_string(&factor_data).unwrap();
        let deserialized: FactorData = serde_json::from_str(&serialized).unwrap();

        assert_eq!(factor_data, deserialized);
    }
}