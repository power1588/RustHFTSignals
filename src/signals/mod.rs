pub mod generator;

pub use generator::SignalGenerator;

use crate::data::factor::FactorData;
use crate::data::signal::Signal;
use crate::infrastructure::error::HftResult;
use async_trait::async_trait;

/// Trait for signal generators
#[async_trait]
pub trait SignalGeneratorTrait: Send + Sync {
    /// Generate trading signal from factor data
    async fn generate(&mut self, factor_data: &FactorData) -> HftResult<Option<Signal>>;
    
    /// Get the name of this signal generator
    fn name(&self) -> &str;
    
    /// Reset the generator state
    fn reset(&mut self);
}