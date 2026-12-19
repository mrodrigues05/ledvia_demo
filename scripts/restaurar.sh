#!/bin/sh
# Restaura um backup feito pelo ledvia-backup. PARE o servidor antes.
#   ledvia-restaurar /backups/ledvia-AAAAMMDDTHHMMSSZ.db [/dados/ledvia.db]
# O banco atual (com -wal e -shm) é guardado ao lado como .antes-<data>,
# então a restauração pode ser desfeita.
set -eu
BACKUP="${1:?informe o arquivo de backup}"
BANCO="${2:-/dados/ledvia.db}"
[ -f "$BACKUP" ] || { echo "backup não encontrado: $BACKUP" >&2; exit 1; }
sqlite3 "$BACKUP" "PRAGMA integrity_check;" | grep -qx ok || { echo "backup corrompido: $BACKUP" >&2; exit 1; }
# checagem de melhor esforço: só detecta quem está com o banco travado agora;
# um servidor ocioso pode passar. Por isso: pare o servidor antes.
if [ -f "$BANCO" ]; then
  sqlite3 "$BANCO" "PRAGMA busy_timeout=0; BEGIN EXCLUSIVE; COMMIT;" >/dev/null 2>&1 \
    || { echo "o banco está em uso: pare o servidor antes de restaurar" >&2; exit 1; }
  ANTES="$BANCO.antes-$(date -u +%Y%m%dT%H%M%SZ)"
  mv "$BANCO" "$ANTES"
  for s in -wal -shm; do [ -f "$BANCO$s" ] && mv "$BANCO$s" "$ANTES$s"; done
  echo "banco anterior guardado em $ANTES"
fi
cp "$BACKUP" "$BANCO.restaurando"
mv "$BANCO.restaurando" "$BANCO"
sqlite3 "$BANCO" "PRAGMA integrity_check;" | grep -qx ok || { echo "restauração falhou na verificação" >&2; exit 1; }
echo "restaurado: $BANCO ($(sqlite3 "$BANCO" "SELECT COUNT(*) FROM lancamentos;" 2>/dev/null || echo '?') lançamentos)"
