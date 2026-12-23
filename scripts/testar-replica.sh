#!/bin/sh
# Ensaio da réplica fora do servidor (Litestream), com o servidor real:
#   1. sobe o Ledvia sob o Litestream (réplica em pasta local, no lugar do bucket);
#   2. grava dados com o servidor no ar;
#   3. derruba tudo de uma vez (kill -9) e apaga o disco: o servidor "se perdeu";
#   4. sobe um servidor novo, que restaura da réplica, e confere que o dado voltou;
#      repete (grava, perde, restaura) para provar que o restaurado segue replicando;
#   5. confere que, sem banco e sem réplica, ele se recusa a subir vazio.
#   LEDVIA_BIN=target/release/backend sh scripts/testar-replica.sh
set -eu
AQUI="$(cd "$(dirname "$0")" && pwd)"
BIN="$(cd "$(dirname "${LEDVIA_BIN:-target/release/backend}")" && pwd)/$(basename "${LEDVIA_BIN:-target/release/backend}")"
command -v litestream >/dev/null || { echo "instale o litestream (ou ponha no PATH)" >&2; exit 1; }
T="$(mktemp -d)"
PORTA="${PORTA:-18431}"
# derrubar = kill -9 no Litestream e no Ledvia (filho dele) juntos, como um servidor que
# cai de uma vez. O Litestream é achado pelo caminho do ensaio na linha de comando.
derrubar() {
  for p in $(pgrep -f "$T/" 2>/dev/null); do pkill -9 -P "$p" 2>/dev/null || true; kill -9 "$p" 2>/dev/null || true; done
  rm -f "$T/pid"; sleep 1
}
trap 'derrubar; rm -rf "$T"' EXIT
# a configuração que vai na imagem; a réplica é uma pasta local, ou um bucket com REPLICA_URL
# (e REPLICA_ERRADA, uma URL vazia no mesmo bucket), por exemplo um S3 de teste
REPLICA="${REPLICA_URL:-file://$T/replica}"
ERRADA="${REPLICA_ERRADA:-file://$T/url-errada}"
# cópia do arquivo da imagem dentro de $T: o caminho na linha de comando identifica o Litestream do ensaio
cp "$AQUI/../deploy/litestream.yml" "$T/litestream.yml"
subir() {
  ( cd "$T" && DATABASE_URL="sqlite://$T/dados/ledvia.db?mode=rwc" PORT="$PORTA" AGENDADOR=desligado APP_URL="http://localhost:$PORTA" \
      CHAVE_CREDENCIAIS="$(printf '%032d' 0 | base64)" LITESTREAM_REPLICA_URL="$REPLICA" LITESTREAM_CONFIG="$T/litestream.yml" \
      LEDVIA_BIN="$BIN" "$@" sh "$AQUI/iniciar.sh" > "$T/log" 2>&1 & echo $! > "$T/pid" )
  for _ in $(seq 1 60); do
    curl -sf "http://localhost:$PORTA/api/saude" >/dev/null 2>&1 && return 0
    kill -0 "$(cat "$T/pid")" 2>/dev/null || return 1
    sleep 0.5
  done
  return 1
}

mkdir -p "$T/dados"
# primeiro deploy: sem réplica, precisa da permissão explícita
if subir; then echo "FALHOU: subiu sem banco e sem réplica" >&2; exit 1; fi
grep -q "LITESTREAM_BANCO_NOVO=1" "$T/log" || { echo "FALHOU: recusa sem explicação" >&2; cat "$T/log" >&2; exit 1; }
derrubar
subir env LITESTREAM_BANCO_NOVO=1 || { echo "FALHOU: não subiu no primeiro deploy" >&2; cat "$T/log" >&2; exit 1; }
# grava com o servidor no ar (como o app grava: WAL, conexão concorrente)
sqlite3 "$T/dados/ledvia.db" ".timeout 5000" "CREATE TABLE ensaio_replica (id INTEGER PRIMARY KEY, centavos INTEGER);
  WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000) INSERT INTO ensaio_replica (centavos) SELECT i * 7 FROM n;"
ESPERADO="$(sqlite3 "$T/dados/ledvia.db" "SELECT SUM(centavos) FROM ensaio_replica;")"
TABELAS="$(sqlite3 "$T/dados/ledvia.db" "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE '\_litestream%' ESCAPE '\';")"
sleep 5   # a réplica recebe as mudanças a cada segundo (o Litestream cria _litestream_lock e _litestream_seq no banco; ficam fora da comparação)
derrubar
rm -rf "$T/dados" && mkdir -p "$T/dados"   # o disco se perdeu
subir || { echo "FALHOU: servidor novo não subiu" >&2; cat "$T/log" >&2; exit 1; }
grep -q "restaurado da réplica" "$T/log" || { echo "FALHOU: não restaurou" >&2; cat "$T/log" >&2; exit 1; }
[ "$(sqlite3 "$T/dados/ledvia.db" "SELECT SUM(centavos) FROM ensaio_replica;")" = "$ESPERADO" ] || { echo "FALHOU: dado não voltou" >&2; exit 1; }
DEPOIS="$(sqlite3 "$T/dados/ledvia.db" "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE '\_litestream%' ESCAPE '\';")"; [ "$DEPOIS" = "$TABELAS" ] || { echo "FALHOU: tabelas diferentes ($TABELAS antes, $DEPOIS depois)" >&2; sqlite3 "$T/dados/ledvia.db" "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY 1;" | tr "\n" " " >&2; exit 1; }
curl -sf "http://localhost:$PORTA/api/saude" >/dev/null || { echo "FALHOU: servidor restaurado não responde" >&2; exit 1; }
# o servidor restaurado continua replicando: grava mais, perde o disco de novo, restaura de novo
sqlite3 "$T/dados/ledvia.db" ".timeout 5000" "INSERT INTO ensaio_replica (centavos) VALUES (123);"
sleep 5
derrubar
rm -rf "$T/dados" && mkdir -p "$T/dados"
subir || { echo "FALHOU: segunda restauração não subiu" >&2; cat "$T/log" >&2; exit 1; }
[ "$(sqlite3 "$T/dados/ledvia.db" "SELECT SUM(centavos) FROM ensaio_replica;")" = "$((ESPERADO + 123))" ] || { echo "FALHOU: gravação depois da restauração não voltou" >&2; exit 1; }
derrubar
# réplica apontando para lugar vazio (URL errada depois de um desastre): recusa subir
rm -rf "$T/dados" && mkdir -p "$T/dados"
if subir env LITESTREAM_REPLICA_URL="$ERRADA"; then echo "FALHOU: subiu vazio com a URL errada" >&2; exit 1; fi
echo "ensaio da réplica fora do servidor: ok (5.000 linhas, soma $ESPERADO centavos, $TABELAS tabelas)"
