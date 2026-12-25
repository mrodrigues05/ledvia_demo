#!/usr/bin/env bash
# Monta a demonstração estática da v1 em frontend/dist-demo.
#   scripts/demo/montar.sh caminho/para/demo-dados
# (a pasta demo-dados vem de scripts/demo/gravar.cjs)
# CONTATO="https://wa.me/55..." liga o botão "Conversar 20 minutos"; sem ele, o botão não aparece.
set -euo pipefail
DADOS="${1:?informe a pasta demo-dados gravada}"
DADOS="$(realpath "$DADOS")"
cd "$(dirname "$0")/../../frontend"
VITE_DEMO=1 VITE_DEMO_CONTATO="${CONTATO:-}" VITE_DEMO_COMPETENCIA="${COMPETENCIA:-2026-11}" npx vite build --outDir dist-demo --emptyOutDir --logLevel warn
cp -r "$DADOS" dist-demo/demo-dados
sed -i 's|<title>Ledvia</title>|<title>Ledvia v1 — demonstração</title>\n    <meta name="claude:search" content="Demonstração navegável da Ledvia v1: fechamento mensal explicado, FP\&amp;A, impostos e cenários, pendências e portal do cliente, com dados fictícios." />|' dist-demo/index.html
echo "pronto: frontend/dist-demo ($(du -sh dist-demo | cut -f1))"
