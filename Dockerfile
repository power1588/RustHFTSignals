# 多阶段构建 Dockerfile for Rust HFT Signals
# 使用最新的 Rust 版本来支持所有依赖
FROM rust:1.82-slim as builder

# 安装必要的系统依赖
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# 设置工作目录
WORKDIR /app

# 复制项目文件
COPY Cargo.toml ./
# 不复制 Cargo.lock，让 Docker 构建时生成兼容版本

# 创建一个虚拟的 main.rs 来预编译依赖
RUN mkdir src && echo "fn main() {}" > src/main.rs
RUN cargo build --release --example comprehensive_factors_demo_containerized
RUN rm -rf src

# 复制源代码
COPY src/ ./src/
COPY examples/ ./examples/

# 构建应用（使用容器化版本）
RUN cargo build --release --example comprehensive_factors_demo_containerized

# 运行时镜像
FROM debian:bookworm-slim

# 安装运行时依赖
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

# 创建非 root 用户
RUN useradd -r -s /bin/false hftuser

# 设置工作目录
WORKDIR /app

# 从构建阶段复制二进制文件
COPY --from=builder /app/target/release/examples/comprehensive_factors_demo_containerized /app/hft_signals

# 创建配置目录
RUN mkdir -p /app/config && chown -R hftuser:hftuser /app

# 切换到非 root 用户
USER hftuser

# 暴露端口（如果需要）
EXPOSE 8080

# 设置环境变量
ENV RUST_LOG=info
ENV RUST_BACKTRACE=1

# 健康检查
HEALTHCHECK --interval=30s --timeout=10s --start-period=5s --retries=3 \
    CMD pgrep -f hft_signals || exit 1

# 启动应用
CMD ["./hft_signals"]