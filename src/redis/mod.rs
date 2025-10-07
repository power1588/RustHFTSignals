// Redis integration module
// TODO: Implement Redis pub/sub for signal distribution

pub mod client;
pub mod publisher;
pub mod signal_publisher;

pub use client::{RedisClient, RedisConfig};
pub use signal_publisher::SignalPublisher;