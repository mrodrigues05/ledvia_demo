# Ledvia: imagem única (back-end Rust servindo o front-end compilado).
#   docker build -t ledvia .
#   docker run -p 8080:8080 -v ledvia-dados:/dados \
#     -e CHAVE_CREDENCIAIS="$(openssl rand -base64 32)" -e ANTHROPIC_API_KEY=... ledvia
# Guarde a CHAVE_CREDENCIAIS: sem ela, as credenciais de ERP gravadas não abrem.

FROM node:22-bookworm-slim AS frontend
WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM rust:1.97-bookworm AS backend
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY dados/ dados/
COPY backend/ backend/
RUN cargo build --release -p backend

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates sqlite3 \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --home /dados ledvia \
 && mkdir -p /dados /backups && chown ledvia /dados /backups
COPY --from=backend /app/target/release/backend /usr/local/bin/ledvia
COPY --from=frontend /app/frontend/dist /srv/frontend
COPY scripts/backup.sh /usr/local/bin/ledvia-backup
COPY scripts/restaurar.sh /usr/local/bin/ledvia-restaurar
USER ledvia
WORKDIR /dados
ENV DATABASE_URL="sqlite:///dados/ledvia.db?mode=rwc" \
    FRONTEND_DIST=/srv/frontend \
    PORT=8080 \
    EXIGIR_2FA_SOCIO=1 \
    RUST_LOG=info
EXPOSE 8080
VOLUME ["/dados"]
HEALTHCHECK --interval=30s --timeout=3s CMD ["sh", "-c", "exec 3<>/dev/tcp/127.0.0.1/8080 || exit 1"]
CMD ["ledvia"]
