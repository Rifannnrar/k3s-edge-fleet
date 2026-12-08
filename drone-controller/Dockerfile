FROM rust:1-slim-trixie AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:trixie-slim
RUN useradd --system --uid 10001 --user-group --no-create-home app
WORKDIR /app
COPY --from=builder /build/target/release/drone-controller /app/drone-controller
USER 10001:10001
EXPOSE 8081
CMD ["/app/drone-controller"]
