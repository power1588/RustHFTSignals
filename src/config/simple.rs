use crate::infrastructure::error::{HftResult, config_error};
use serde::{Deserialize, Serialize};
use std::path::Path;
use validator::Validate;

use super::subscription::Subscription;

/// Simplified configuration structure for the HFT signal system
#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct SimpleConfig {
    pub exchange: ExchangeConfig,
    pub monitoring: MonitoringConfig,
}

/// Exchange configuration
#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct ExchangeConfig {
    pub name: String,
    pub api_key: Option<String>,
    pub secret_key: Option<String>,
    #[validate(url(message = "Invalid REST API base URL"))]
    pub rest_api_base_url: String,
    #[validate(url(message = "Invalid WebSocket base URL"))]
    pub websocket_base_url: String,
    pub subscriptions: Vec<Subscription>,
}

/// Logging configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoggingConfig {
    pub log_level: String,
    pub json_format: bool,
    pub log_file: Option<String>,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            log_level: "info".to_string(),
            json_format: false,
            log_file: None,
        }
    }
}

/// Monitoring configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitoringConfig {
    #[serde(flatten)]
    pub logging: LoggingConfig,
}

impl SimpleConfig {
    /// Load configuration from a YAML file
    pub fn from_file<P: AsRef<Path>>(path: P) -> HftResult<Self> {
        let content = std::fs::read_to_string(path.as_ref())
            .map_err(|e| config_error(format!("Failed to read config file: {}", e)))?;
        
        let mut config: SimpleConfig = serde_yaml::from_str(&content)
            .map_err(|e| config_error(format!("Failed to parse config file: {}", e)))?;
        
        config.expand_env_vars()?;
        config.validate_config()?;
        
        Ok(config)
    }
    
    /// Expand environment variables in configuration
    fn expand_env_vars(&mut self) -> HftResult<()> {
        if let Some(ref mut api_key) = self.exchange.api_key {
            *api_key = expand_env_var(api_key)?;
        }
        
        if let Some(ref mut secret_key) = self.exchange.secret_key {
            *secret_key = expand_env_var(secret_key)?;
        }
        
        Ok(())
    }
    
    /// Validate configuration
    fn validate_config(&self) -> HftResult<()> {
        self.validate()
            .map_err(|e| config_error(format!("Configuration validation failed: {}", e)))?;
        
        if self.exchange.subscriptions.is_empty() {
            return Err(config_error("At least one subscription must be configured"));
        }
        
        Ok(())
    }
    
    /// Get log level as tracing::Level
    pub fn log_level(&self) -> tracing::Level {
        match self.monitoring.logging.log_level.to_lowercase().as_str() {
            "trace" => tracing::Level::TRACE,
            "debug" => tracing::Level::DEBUG,
            "info" => tracing::Level::INFO,
            "warn" => tracing::Level::WARN,
            "error" => tracing::Level::ERROR,
            _ => tracing::Level::INFO,
        }
    }
}

/// Expand environment variables in a string
fn expand_env_var(value: &str) -> HftResult<String> {
    if value.starts_with("${") && value.ends_with('}') {
        let var_name = &value[2..value.len() - 1];
        std::env::var(var_name)
            .map_err(|_| config_error(format!("Environment variable {} not found", var_name)))
    } else {
        Ok(value.to_string())
    }
}