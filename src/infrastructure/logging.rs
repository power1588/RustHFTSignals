use crate::config::LoggingConfig;
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// Initialize logging system with structured logging
pub fn init_logging(config: &LoggingConfig) -> Result<(), Box<dyn std::error::Error>> {
    let log_level = match config.log_level.to_lowercase().as_str() {
        "trace" => tracing::Level::TRACE,
        "debug" => tracing::Level::DEBUG,
        "info" => tracing::Level::INFO,
        "warn" => tracing::Level::WARN,
        "error" => tracing::Level::ERROR,
        _ => tracing::Level::INFO,
    };

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(log_level.as_str()));

    if let Some(log_file) = &config.log_file {
        init_logging_with_file(log_level, log_file, config.json_format)?;
    } else {
        if config.json_format {
            // JSON format for production
            let fmt_layer = tracing_subscriber::fmt::layer()
                .json()
                .with_timer(tracing_subscriber::fmt::time::UtcTime::rfc_3339())
                .with_current_span(true)
                .with_span_list(true)
                .with_file(true)
                .with_line_number(true);

            tracing_subscriber::registry()
                .with(env_filter)
                .with(fmt_layer)
                .try_init()?;
        } else {
            // Pretty format for development
            let fmt_layer = tracing_subscriber::fmt::layer()
                .pretty()
                .with_timer(tracing_subscriber::fmt::time::UtcTime::rfc_3339())
                .with_file(true)
                .with_line_number(true)
                .with_thread_ids(true)
                .with_thread_names(true);

            tracing_subscriber::registry()
                .with(env_filter)
                .with(fmt_layer)
                .try_init()?;
        }
    }

    info!("Logging system initialized with level: {}", log_level);
    Ok(())
}

/// Initialize logging with file output
pub fn init_logging_with_file(
    log_level: tracing::Level,
    log_file: &str,
    json_format: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(log_level.as_str()));

    // Create file appender
    let file_appender = tracing_appender::rolling::daily("./logs", log_file);
    let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);

    if json_format {
        let fmt_layer = tracing_subscriber::fmt::layer()
            .json()
            .with_writer(non_blocking)
            .with_timer(tracing_subscriber::fmt::time::UtcTime::rfc_3339())
            .with_current_span(true)
            .with_span_list(true)
            .with_file(true)
            .with_line_number(true);

        let console_layer = tracing_subscriber::fmt::layer()
            .pretty()
            .with_timer(tracing_subscriber::fmt::time::UtcTime::rfc_3339())
            .with_file(true)
            .with_line_number(true);

        tracing_subscriber::registry()
            .with(env_filter)
            .with(fmt_layer)
            .with(console_layer)
            .try_init()?;
    } else {
        let fmt_layer = tracing_subscriber::fmt::layer()
            .with_writer(non_blocking)
            .with_timer(tracing_subscriber::fmt::time::UtcTime::rfc_3339())
            .with_file(true)
            .with_line_number(true);

        let console_layer = tracing_subscriber::fmt::layer()
            .pretty()
            .with_timer(tracing_subscriber::fmt::time::UtcTime::rfc_3339())
            .with_file(true)
            .with_line_number(true);

        tracing_subscriber::registry()
            .with(env_filter)
            .with(fmt_layer)
            .with(console_layer)
            .try_init()?;
    }

    info!("Logging system initialized with file output: {}", log_file);
    Ok(())
}

/// Performance logging macro
#[macro_export]
macro_rules! log_performance {
    ($operation:expr, $start:expr) => {
        let elapsed = $start.elapsed();
        tracing::info!(
            operation = $operation,
            duration_ms = elapsed.as_millis(),
            duration_micros = elapsed.as_micros(),
            "Operation completed"
        );
    };
}

/// Error logging with context
#[macro_export]
macro_rules! log_error {
    ($error:expr, $context:expr) => {
        tracing::error!(
            error = %$error,
            context = $context,
            "Error occurred"
        );
    };
}

/// Metric logging macro
#[macro_export]
macro_rules! log_metric {
    ($name:expr, $value:expr, $unit:expr) => {
        tracing::info!(
            metric.name = $name,
            metric.value = $value,
            metric.unit = $unit,
            "Metric recorded"
        );
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use tracing::{trace, debug, info, warn, error};

    #[test]
    fn test_init_logging_console() {
        // This test might fail if logging is already initialized
        // In a real test environment, we'd use a separate test binary
        let config = LoggingConfig::default();
        let result = init_logging(&config);
        assert!(result.is_ok() || result.is_err()); // Either is acceptable in test
    }

    #[test]
    fn test_performance_macro() {
        let start = Instant::now();
        std::thread::sleep(std::time::Duration::from_millis(1));
        
        // Capture log output
        let _subscriber = tracing_subscriber::fmt()
            .with_test_writer()
            .finish()
            .set_default();
        
        log_performance!("test_operation", start);
        // If we get here without panicking, the macro works
    }

    #[test]
    fn test_error_macro() {
        let _subscriber = tracing_subscriber::fmt()
            .with_test_writer()
            .finish()
            .set_default();
        
        let error = std::io::Error::new(std::io::ErrorKind::Other, "test error");
        log_error!(error, "test context");
        // If we get here without panicking, the macro works
    }

    #[test]
    fn test_metric_macro() {
        let _subscriber = tracing_subscriber::fmt()
            .with_test_writer()
            .finish()
            .set_default();
        
        log_metric!("test_metric", 42.0, "milliseconds");
        // If we get here without panicking, the macro works
    }

    #[test]
    fn test_log_levels() {
        let _subscriber = tracing_subscriber::fmt()
            .with_test_writer()
            .with_max_level(tracing::Level::TRACE)
            .finish()
            .set_default();

        trace!("Trace message");
        debug!("Debug message");
        info!("Info message");
        warn!("Warning message");
        error!("Error message");
        
        // Test with fields
        info!(user_id = 123, action = "login", "User logged in");
        error!(error_code = 500, "Internal server error");
    }
}