use tokio_tungstenite::tungstenite::Error as WsError;
use trust_dns_resolver::error::ResolveError;
use native_tls;
use url::ParseError;
use tokio_tungstenite::tungstenite::http::Error as HttpError;
use std::fmt;
use tokio_tungstenite::tungstenite::http::uri::InvalidUri;

/// HFT系统错误类型
#[derive(Debug)]
pub enum HftError {
    Config(String),
    Connection(String),
    Parse(String),
    Channel(String),
    WebSocket(String),
    Redis(String),
    Io(std::io::Error),
    Json(serde_json::Error),
    Yaml(serde_yaml::Error),
    Url(ParseError),
    Http(HttpError),
    DnsResolve(ResolveError),
    LoggingInitialization(String),
    InvalidInput(String),
    Calculation(String),
    Join(tokio::task::JoinError),
    Csv(csv::Error),
    Tls(String),
    Custom(String),
    InvalidUri(InvalidUri),
}

impl fmt::Display for HftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HftError::Config(s) => write!(f, "Configuration error: {}", s),
            HftError::Connection(s) => write!(f, "Connection error: {}", s),
            HftError::Parse(s) => write!(f, "Parse error: {}", s),
            HftError::Channel(s) => write!(f, "Channel error: {}", s),
            HftError::Redis(s) => write!(f, "Redis error: {}", s),
            HftError::Io(e) => write!(f, "IO error: {}", e),
            HftError::Json(e) => write!(f, "JSON error: {}", e),
            HftError::Yaml(e) => write!(f, "YAML error: {}", e),
            HftError::Url(e) => write!(f, "URL parse error: {}", e),
            HftError::Http(e) => write!(f, "HTTP error: {}", e),
            HftError::DnsResolve(e) => write!(f, "DNS resolution error: {}", e),
            HftError::LoggingInitialization(s) => write!(f, "Logging initialization error: {}", s),
            HftError::InvalidInput(s) => write!(f, "Invalid input: {}", s),
            HftError::Calculation(s) => write!(f, "Calculation error: {}", s),
            HftError::Join(e) => write!(f, "Task join error: {}", e),
            HftError::Csv(e) => write!(f, "CSV error: {}", e),
            HftError::Tls(s) => write!(f, "TLS error: {}", s),
            HftError::Custom(s) => write!(f, "Custom error: {}", s),
            HftError::WebSocket(s) => write!(f, "WebSocket error: {}", s),
            HftError::InvalidUri(e) => write!(f, "Invalid URI: {}", e),
        }
    }
}

impl std::error::Error for HftError {}

impl From<std::io::Error> for HftError {
    fn from(err: std::io::Error) -> HftError {
        HftError::Io(err)
    }
}

impl From<serde_json::Error> for HftError {
    fn from(err: serde_json::Error) -> HftError {
        HftError::Json(err)
    }
}

impl From<serde_yaml::Error> for HftError {
    fn from(err: serde_yaml::Error) -> HftError {
        HftError::Yaml(err)
    }
}

impl From<ParseError> for HftError {
    fn from(err: ParseError) -> HftError {
        HftError::Url(err)
    }
}

impl From<HttpError> for HftError {
    fn from(err: HttpError) -> HftError {
        HftError::Http(err)
    }
}

impl From<ResolveError> for HftError {
    fn from(err: ResolveError) -> HftError {
        HftError::DnsResolve(err)
    }
}

impl From<tokio::task::JoinError> for HftError {
    fn from(err: tokio::task::JoinError) -> HftError {
        HftError::Join(err)
    }
}

impl From<csv::Error> for HftError {
    fn from(err: csv::Error) -> HftError {
        HftError::Csv(err)
    }
}

impl From<InvalidUri> for HftError {
    fn from(err: InvalidUri) -> HftError {
        HftError::InvalidUri(err)
    }
}

impl From<WsError> for HftError {
    fn from(err: WsError) -> Self {
        HftError::WebSocket(err.to_string())
    }
}

impl From<native_tls::Error> for HftError {
    fn from(err: native_tls::Error) -> Self {
        HftError::Tls(err.to_string())
    }
}

/// Result type alias for HFT operations
pub type HftResult<T> = Result<T, HftError>;

/// Retry configuration for operations
#[derive(Debug, Clone)]
pub struct RetryConfig {
    pub max_attempts: u32,
    pub initial_delay: std::time::Duration,
    pub max_delay: std::time::Duration,
    pub backoff_multiplier: f64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            initial_delay: std::time::Duration::from_millis(100),
            max_delay: std::time::Duration::from_secs(10),
            backoff_multiplier: 2.0,
        }
    }
}

/// Helper function to create a configuration error
pub fn config_error<S: Into<String>>(msg: S) -> HftError {
    HftError::Config(msg.into())
}

/// Helper function to create a connection error
pub fn connection_error<S: Into<String>>(msg: S) -> HftError {
    HftError::Connection(msg.into())
}

/// Helper function to create a parse error
pub fn parse_error<S: Into<String>>(msg: S) -> HftError {
    HftError::Parse(msg.into())
}

/// Helper function to create a channel error
pub fn channel_error<S: Into<String>>(msg: S) -> HftError {
    HftError::Channel(msg.into())
}

/// Helper function to create a WebSocket error
pub fn websocket_error<S: Into<String>>(msg: S) -> HftError {
    HftError::WebSocket(msg.into())
}

/// Helper function to create a Redis error
pub fn redis_error<S: Into<String>>(msg: S) -> HftError {
    HftError::Redis(msg.into())
}

/// Helper function to create an invalid input error
pub fn invalid_input_error<S: Into<String>>(msg: S) -> HftError {
    HftError::InvalidInput(msg.into())
}

/// Helper function to create a calculation error
pub fn calculation_error<S: Into<String>>(msg: S) -> HftError {
    HftError::Calculation(msg.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_creation() {
        let config_err = config_error("Invalid configuration");
        assert!(matches!(config_err, HftError::Config(_)));
        
        let connection_err = connection_error("Connection failed");
        assert!(matches!(connection_err, HftError::Connection(_)));
        
        let parse_err = parse_error("Invalid data format");
        assert!(matches!(parse_err, HftError::Parse(_)));
    }

    #[test]
    fn test_error_display() {
        let error = HftError::Config("Test error".to_string());
        assert_eq!(error.to_string(), "Configuration error: Test error");
        
        let error = HftError::InvalidInput("Bad input".to_string());
        assert_eq!(error.to_string(), "Invalid input: Bad input");
    }

    #[test]
    fn test_retry_config_default() {
        let config = RetryConfig::default();
        assert_eq!(config.max_attempts, 3);
        assert_eq!(config.initial_delay, std::time::Duration::from_millis(100));
        assert_eq!(config.max_delay, std::time::Duration::from_secs(10));
        assert_eq!(config.backoff_multiplier, 2.0);
    }

    #[test]
    fn test_result_type() {
        fn success_function() -> HftResult<i32> {
            Ok(42)
        }
        
        fn error_function() -> HftResult<i32> {
            Err(config_error("Test error"))
        }
        
        assert!(success_function().is_ok());
        assert!(error_function().is_err());
    }
}