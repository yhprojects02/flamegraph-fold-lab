FROM rust:1.83-alpine AS builder
WORKDIR /app
COPY Cargo.toml ./
COPY src ./src
COPY web ./web
RUN cargo build --release

FROM alpine:3.20
WORKDIR /app
COPY --from=builder /app/target/release/flamegraph-fold-lab /usr/local/bin/flamegraph-fold-lab
ENV PORT=8080
EXPOSE 8080
ENTRYPOINT ["flamegraph-fold-lab"]
