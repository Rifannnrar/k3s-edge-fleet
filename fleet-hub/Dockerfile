FROM rust:1-slim-trixie AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY static ./static
RUN cargo build --release --locked

FROM debian:trixie-slim
RUN useradd --system --uid 10001 --user-group --no-create-home app
WORKDIR /app
COPY --from=builder /build/target/release/fleet-hub /app/fleet-hub
USER 10001:10001
EXPOSE 8080
CMD ["/app/fleet-hub"]
