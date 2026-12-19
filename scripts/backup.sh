#!/bin/sh
# Cópia consistente do banco com o servidor no ar (API de backup do SQLite,
# segura com WAL). Mantém as últimas N cópias.
#   ledvia-backup [/dados/ledvia.db] [/backups] [14]
set -eu
BANCO="${1:-/dados/ledvia.db}"
DESTINO="${2:-/backups}"
MANTER="${3:-14}"
mkdir -p "$DESTINO"
ARQ="$DESTINO/ledvia-$(date -u +%Y%m%dT%H%M%SZ).db"
sqlite3 "$BANCO" ".backup '$ARQ'"
sqlite3 "$ARQ" "PRAGMA integrity_check;" | grep -qx ok || { echo "backup corrompido: $ARQ" >&2; exit 1; }
ls -1t "$DESTINO"/ledvia-*.db | tail -n +"$((MANTER + 1))" | xargs -r rm -f
echo "backup ok: $ARQ"
