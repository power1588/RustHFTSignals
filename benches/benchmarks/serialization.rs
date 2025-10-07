use criterion::{black_box, criterion_group, Criterion};
use hft_data_processor::data::serialization::{MessageSerializer, SerializationConfig, SerializationFormat};
use hft_data_processor::data::signal::Signal;
use hft_data_processor::data::signal::SignalType;
use chrono::Utc;

fn create_test_signal() -> Signal {
    Signal::new(
        "BTCUSDT".to_string(),
        SignalType::Buy,
        0.8,
        Utc::now(),
        None,
    )
}

pub fn bench_serialization(c: &mut Criterion) {
    let mut group = c.benchmark_group("Serialization");
    let signal = create_test_signal();
    let mut serializer = MessageSerializer::new(Default::default());

    group.bench_function("JSON Serialization", |b| {
        b.iter(|| {
            black_box(serializer.serialize_signal(&signal).unwrap());
        });
    });

    let serialized_json = serializer.serialize_signal(&signal).unwrap();
    group.bench_function("JSON Deserialization", |b| {
        b.iter(|| {
            black_box(serializer.deserialize_signal(&serialized_json).unwrap());
        });
    });

    let mut bincode_config = SerializationConfig::default();
    bincode_config.default_format = SerializationFormat::Binary;
    serializer.update_config(bincode_config);

    group.bench_function("Bincode Serialization", |b| {
        b.iter(|| {
            black_box(serializer.serialize_signal(&signal).unwrap());
        });
    });

    let serialized_bincode = serializer.serialize_signal(&signal).unwrap();
    group.bench_function("Bincode Deserialization", |b| {
        b.iter(|| {
            black_box(serializer.deserialize_signal(&serialized_bincode).unwrap());
        });
    });

    let mut msgpack_config = SerializationConfig::default();
    msgpack_config.default_format = SerializationFormat::MessagePack;
    serializer.update_config(msgpack_config);

    group.bench_function("MessagePack Serialization", |b| {
        b.iter(|| {
            black_box(serializer.serialize_signal(&signal).unwrap());
        });
    });

    let serialized_msgpack = serializer.serialize_signal(&signal).unwrap();
    group.bench_function("MessagePack Deserialization", |b| {
        b.iter(|| {
            black_box(serializer.deserialize_signal(&serialized_msgpack).unwrap());
        });
    });

    group.finish();
}

criterion_group!(benches, bench_serialization);