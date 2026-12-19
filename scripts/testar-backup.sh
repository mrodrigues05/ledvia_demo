#!/bin/sh
# Ensaio de backup e restauração (rode em CI ou antes de cada versão):
# cria um banco, faz backup, altera o banco e restaura; o dado volta.
set -eu
AQUI="$(cd "$(dirname "$0")" && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
sqlite3 "$T/ledvia.db" "PRAGMA journal_mode=WAL; CREATE TABLE lancamentos (id INTEGER PRIMARY KEY, valor REAL); INSERT INTO lancamentos (valor) VALUES (10.5), (20.25);" >/dev/null
sh "$AQUI/backup.sh" "$T/ledvia.db" "$T/backups" 3 >/dev/null
for i in 1 2 3 4; do sleep 1; sh "$AQUI/backup.sh" "$T/ledvia.db" "$T/backups" 3 >/dev/null; done
[ "$(ls "$T/backups" | wc -l)" -eq 3 ] || { echo "FALHOU: retenção deveria manter 3 cópias" >&2; exit 1; }
COPIA="$(ls -1t "$T/backups"/ledvia-*.db | head -1)"
sqlite3 "$T/ledvia.db" "DELETE FROM lancamentos;"
# com o banco travado por outro processo, a restauração recusa
( sqlite3 "$T/ledvia.db" "BEGIN EXCLUSIVE; SELECT 1;" ".shell sleep 2" "COMMIT;" >/dev/null 2>&1 & )
sleep 0.5
if sh "$AQUI/restaurar.sh" "$COPIA" "$T/ledvia.db" >/dev/null 2>&1; then echo "FALHOU: restaurou com o banco em uso" >&2; exit 1; fi
sleep 2
sh "$AQUI/restaurar.sh" "$COPIA" "$T/ledvia.db" >/dev/null
[ "$(sqlite3 "$T/ledvia.db" "SELECT SUM(valor) FROM lancamentos;")" = "30.75" ] || { echo "FALHOU: dado não voltou" >&2; exit 1; }
ls "$T"/ledvia.db.antes-* >/dev/null || { echo "FALHOU: banco anterior não foi guardado" >&2; exit 1; }
echo "ensaio de backup e restauração: ok"
