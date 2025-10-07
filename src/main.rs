use hft_data_processor::config::Config;
use hft_data_processor::data::market::MarketData;
use hft_data_processor::exchange::binance::BinanceWebSocketClient;
use hft_data_processor::factors::{FactorCalculator, OrderFlowImbalanceCalculator};
use hft_data_processor::infrastructure::error::{HftError, HftResult, RetryConfig};
use hft_data_processor::infrastructure::logging;
use hft_data_processor::signals::{SignalGenerator, SignalGeneratorTrait};
use tokio::sync::mpsc;
use tracing::{error, info, warn};

#[tokio::main]
async fn main() -> HftResult<()> {
    // Load configuration
    let config = Config::from_file("config/default.yaml")?;

    // Initialize logging
    logging::init_logging(&config.monitoring.logging)
        .map_err(|e| HftError::LoggingInitialization(e.to_string()))?;

    info!("Starting HFT Signal Generation System");

    // Create channels for data pipeline
    let (market_data_tx, mut market_data_rx) = mpsc::channel::<MarketData>(1000);
    let (factor_tx, mut factor_rx) = mpsc::channel(1000);
    let (signal_tx, mut signal_rx) = mpsc::channel(1000);

    // Create WebSocket client
    let mut ws_client = BinanceWebSocketClient::new(
        config.exchange.clone(),
        RetryConfig {
            max_attempts: 3,
            initial_delay: std::time::Duration::from_secs(1),
            max_delay: std::time::Duration::from_secs(5),
            backoff_multiplier: 2.0,
        },
        market_data_tx,
    );

    // Connect and subscribe to market data
    info!("Connecting to Binance WebSocket...");
    ws_client.connect().await?;
    ws_client.subscribe().await?;
    info!("Successfully connected and subscribed to market data streams");

    // Create factor calculator
    let mut ofi_calculator = OrderFlowImbalanceCalculator::new(
        100, // 100ms window
        5,   // minimum 5 trades
    );

    // Create signal generator
    let mut signal_generator = SignalGenerator::new(
        0.3,  // buy threshold
        -0.3, // sell threshold
        0.1,  // min strength
        1.0,  // max strength
    );

    // Spawn WebSocket message processing task
    let ws_handle = tokio::spawn(async move {
        if let Err(e) = ws_client.process_messages().await {
            error!(error = %e, "WebSocket processing failed");
        }
    });

    // Spawn factor calculation task
    let factor_handle = tokio::spawn(async move {
        info!("Starting factor calculation task");
        while let Some(market_data) = market_data_rx.recv().await {
            match ofi_calculator.calculate(&market_data).await {
                Ok(Some(factor_data)) => {
                    info!(
                        symbol = %factor_data.symbol,
                        factor = %factor_data.factor_name,
                        value = %factor_data.value,
                        "Factor calculated"
                    );
                    
                    if let Err(e) = factor_tx.send(factor_data).await {
                        error!(error = %e, "Failed to send factor data");
                        break;
                    }
                }
                Ok(None) => {
                    // No factor generated (normal for order book updates or insufficient data)
                }
                Err(e) => {
                    warn!(error = %e, "Factor calculation failed");
                }
            }
        }
        info!("Factor calculation task ended");
    });

    // Spawn signal generation task
    let signal_handle = tokio::spawn(async move {
        info!("Starting signal generation task");
        while let Some(factor_data) = factor_rx.recv().await {
            match signal_generator.generate(&factor_data).await {
                Ok(Some(signal)) => {
                    info!(
                        symbol = %signal.symbol,
                        signal_type = ?signal.signal_type,
                        strength = %signal.strength,
                        "Signal generated"
                    );
                    
                    if let Err(e) = signal_tx.send(signal).await {
                        error!(error = %e, "Failed to send signal");
                        break;
                    }
                }
                Ok(None) => {
                    // No signal generated (factor not strong enough)
                }
                Err(e) => {
                    warn!(error = %e, "Signal generation failed");
                }
            }
        }
        info!("Signal generation task ended");
    });

    // Main signal processing loop
    info!("Starting main signal processing loop");
    while let Some(signal) = signal_rx.recv().await {
        info!(
            signal_id = %signal.id,
            symbol = %signal.symbol,
            signal_type = ?signal.signal_type,
            strength = %signal.strength,
            timestamp = %signal.timestamp,
            "Processing trading signal"
        );

        // TODO: Publish signal to Redis
        // TODO: Send signal to trading execution system
        
        // For now, just log the signal details
        if let Some(factor_value) = signal.metadata.get("factor_value") {
            info!(
                factor_value = %factor_value,
                "Signal metadata"
            );
        }
    }

    // Wait for all tasks to complete
    info!("Shutting down...");
    
    // Note: In a real application, you'd want to handle graceful shutdown
    // by listening for SIGINT/SIGTERM and properly closing all tasks
    tokio::try_join!(ws_handle, factor_handle, signal_handle)?;

    info!("HFT Signal Generation System stopped");
    Ok(())
}
