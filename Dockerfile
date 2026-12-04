FROM rust:1.89 as builder
WORKDIR /app
COPY . .
RUN cargo build --release

FROM debian:bookworm-slim
COPY --from=builder /app/target/release/darb-api /app/corssa-api
CMD ["/app/corssa-api"]
