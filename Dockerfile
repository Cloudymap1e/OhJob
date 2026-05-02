FROM rust:1.91-bookworm AS builder
WORKDIR /workspace
COPY . .
RUN cargo build --release -p app-web

FROM debian:bookworm-slim AS runtime
ARG INSTALL_TECTONIC=false
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl libssl3 \
    && rm -rf /var/lib/apt/lists/*
RUN if [ "$INSTALL_TECTONIC" = "true" ]; then \
      curl --proto '=https' --tlsv1.2 -fsSL https://drop-sh.fullyjustified.net | sh; \
      cp ~/.local/bin/tectonic /usr/local/bin/tectonic || true; \
    fi
WORKDIR /app
COPY --from=builder /workspace/target/release/app-web /usr/local/bin/app-web
COPY templates /app/templates
COPY static /app/static
COPY migrations /app/migrations
ENV APP_ADDR=0.0.0.0:3000
EXPOSE 3000
CMD ["app-web"]
