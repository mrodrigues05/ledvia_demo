#!/bin/sh
# Entrada do contêiner. Com LITESTREAM_REPLICA_URL:
#   1. servidor novo (sem banco): restaura a última versão da réplica antes de subir;
#   2. sobe o Ledvia sob o Litestream, que replica cada mudança para fora do servidor.
# Sem a variável, sobe só o Ledvia e avisa: o backup fica no mesmo disco do banco.
set -eu
# o caminho do banco vem do DATABASE_URL do app (sqlite:///dados/ledvia.db?mode=rwc)
if [ -z "${LEDVIA_DB:-}" ]; then
  case "${DATABASE_URL:-}" in
    sqlite://*) LEDVIA_DB="${DATABASE_URL#sqlite://}"; LEDVIA_DB="${LEDVIA_DB%%\?*}" ;;
    *) LEDVIA_DB=/dados/ledvia.db ;;
  esac
fi
export LEDVIA_DB
# Cloudflare R2 (plano grátis): com R2_CONTA (id da conta), R2_BUCKET e a chave da API do R2
# (R2_ACCESS_KEY_ID / R2_SECRET_ACCESS_KEY), monta a réplica sozinho. Os arquivos originais vão
# para o mesmo bucket (arquivos-originais/), com as mesmas credenciais.
if [ -z "${LITESTREAM_REPLICA_URL:-}" ] && [ -n "${R2_CONTA:-}" ] && [ -n "${R2_BUCKET:-}" ]; then
  if [ -z "${R2_ACCESS_KEY_ID:-}" ] || [ -z "${R2_SECRET_ACCESS_KEY:-}" ]; then
    echo "ERRO: R2_CONTA e R2_BUCKET definidos, mas faltam R2_ACCESS_KEY_ID e R2_SECRET_ACCESS_KEY" >&2
    exit 1
  fi
  LITESTREAM_REPLICA_URL="s3://$R2_BUCKET/ledvia.db?endpoint=https://$R2_CONTA.r2.cloudflarestorage.com&region=auto"
  LITESTREAM_ACCESS_KEY_ID="$R2_ACCESS_KEY_ID"
  LITESTREAM_SECRET_ACCESS_KEY="$R2_SECRET_ACCESS_KEY"
  export LITESTREAM_REPLICA_URL LITESTREAM_ACCESS_KEY_ID LITESTREAM_SECRET_ACCESS_KEY
  echo "réplica no Cloudflare R2: bucket $R2_BUCKET"
fi
CONFIG="${LITESTREAM_CONFIG:-/etc/litestream.yml}"
APP="${LEDVIA_BIN:-ledvia}"
if [ -z "${LITESTREAM_REPLICA_URL:-}" ]; then
  echo "AVISO: LITESTREAM_REPLICA_URL não definida; sem réplica fora do servidor" >&2
  exec "$APP"
fi
if [ ! -f "$LEDVIA_DB" ]; then
  echo "banco não encontrado em $LEDVIA_DB: restaurando da réplica"
  # réplica inalcançável (rede, credencial) = erro e o contêiner não sobe
  litestream restore -config "$CONFIG" -if-replica-exists "$LEDVIA_DB"
  if [ -f "$LEDVIA_DB" ]; then
    sqlite3 "$LEDVIA_DB" "PRAGMA integrity_check;" | grep -qx ok || { echo "ERRO: banco restaurado não passou na verificação" >&2; exit 1; }
    echo "restaurado da réplica: $LEDVIA_DB"
  elif [ "${LITESTREAM_BANCO_NOVO:-}" = "1" ]; then
    echo "réplica vazia e LITESTREAM_BANCO_NOVO=1: começando com banco novo"
  else
    # sem isto, uma URL digitada errada depois de um desastre subiria um banco vazio
    # e a réplica nova tomaria o lugar da antiga
    echo "ERRO: não há banco local nem réplica em LITESTREAM_REPLICA_URL." >&2
    echo "Confira a URL. Se é o primeiro deploy, suba uma vez com LITESTREAM_BANCO_NOVO=1." >&2
    exit 1
  fi
fi
exec litestream replicate -config "$CONFIG" -exec "$APP"
