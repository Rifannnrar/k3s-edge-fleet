FROM debian:trixie-slim
WORKDIR /app
COPY target/release/drone-controller /app/drone-controller
EXPOSE 8081
CMD ["/app/drone-controller"]
