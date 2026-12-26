# Ledvia: imagem única (back-end Rust servindo o front-end compilado).
#   docker build -t ledvia .
#   docker run -p 8080:8080 -v ledvia-dados:/dados \
#     -e CHAVE_CREDENCIAIS="$(openssl rand -base64 32)" -e ANTHROPIC_API_KEY=... ledvia
# Guarde a CHAVE_CREDENCIAIS: sem ela, as credenciais de ERP gravadas não abrem.
# Réplica fora do servidor (recomendado em produção): some -e LITESTREAM_REPLICA_URL=s3://...
# e as credenciais do bucket; ver "Backup" no README.

FROM node:22-bookworm-slim AS frontend
WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM rust:1.97-bookworm AS backend
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY motor/ motor/
COPY dados/ dados/
COPY backend/ backend/
COPY decisao/ decisao/
RUN cargo build --release -p backend

# Litestream: versão fixa, conferida pelo SHA-256 publicado na release
FROM debian:bookworm-slim AS litestream
ARG LITESTREAM_VERSAO=0.5.21
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
RUN set -eu; \
    case "${TARGETARCH:-amd64}" in \
      amd64) ARQ=x86_64; SHA=c6bf22d41d4d33a1b7bdcab72babba74f412d20b3404ac4079dd32902c914cb6 ;; \
      arm64) ARQ=arm64;  SHA=9633042e7586712b44412c8e4326175cb27ffd23f44696a2cea82100685be066 ;; \
      *) echo "arquitetura sem Litestream: ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/ls.tar.gz "https://github.com/benbjohnson/litestream/releases/download/v${LITESTREAM_VERSAO}/litestream-${LITESTREAM_VERSAO}-linux-${ARQ}.tar.gz"; \
    echo "${SHA}  /tmp/ls.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/ls.tar.gz -C /usr/local/bin litestream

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
COPY --from=litestream /usr/local/bin/litestream /usr/local/bin/litestream
COPY deploy/litestream.yml /etc/litestream.yml
COPY scripts/iniciar.sh /usr/local/bin/ledvia-iniciar
USER ledvia
WORKDIR /dados
ENV DATABASE_URL="sqlite:///dados/ledvia.db?mode=rwc" \
    FRONTEND_DIST=/srv/frontend \
    PORT=8080 \
    EXIGIR_2FA_SOCIO=1 \
    RUST_LOG=info
EXPOSE 8080
VOLUME ["/dados"]
# bash (o sh do Debian é o dash, que não tem /dev/tcp)
HEALTHCHECK --interval=30s --timeout=3s CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/${PORT:-8080}"]
# com LITESTREAM_REPLICA_URL: restaura se o disco está vazio e replica cada mudança
CMD ["ledvia-iniciar"]
