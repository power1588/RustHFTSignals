use criterion::{criterion_group, Criterion};

pub fn bench_initialization(c: &mut Criterion) {
    c.bench_function("initialization", |b| b.iter(|| {
        // 在这里放置初始化代码
    }));
}

criterion_group!(benches, bench_initialization);