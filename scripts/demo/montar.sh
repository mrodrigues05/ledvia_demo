#!/usr/bin/env bash
# Monta a demonstração estática da v1 em frontend/dist-demo.
#   scripts/demo/montar.sh caminho/para/demo-dados.json
# (demo-dados.json vem de scripts/demo/gravar.cjs)
set -euo pipefail
DADOS="${1:?informe o demo-dados.json gravado}"
cd "$(dirname "$0")/../../frontend"
VITE_DEMO=1 VITE_DEMO_COMPETENCIA="${COMPETENCIA:-2026-11}" npx vite build --outDir dist-demo --emptyOutDir --logLevel warn
cp "$DADOS" dist-demo/demo-dados.json
sed -i 's|<title>Ledvia</title>|<title>Ledvia v1 — demonstração</title>\n    <meta name="claude:search" content="Demonstração navegável da Ledvia v1: fechamento mensal explicado, FP\&amp;A, impostos e cenários, pendências e portal do cliente, com dados fictícios." />|' dist-demo/index.html
echo "pronto: frontend/dist-demo ($(du -sh dist-demo | cut -f1))"
