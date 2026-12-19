#!/usr/bin/env bash
# Monta a Ledvia que roda inteira no navegador em frontend/dist-local:
# motor de cálculo em WebAssembly + IA do Claude de quem abre a página
# (artefato com a capacidade "sample"). Envie uma planilha e pronto.
#   scripts/demo/montar-local.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo build -p motor --target wasm32-unknown-unknown --profile wasm
cp target/wasm32-unknown-unknown/wasm/motor.wasm frontend/public/motor.wasm
cd frontend
VITE_LOCAL=1 npx vite build --outDir dist-local --emptyOutDir --logLevel warn
base64 -w0 dist-local/exemplo-planilha-baguncada.xlsx > dist-local/exemplo-planilha-baguncada.xlsx.b64.txt
rm dist-local/exemplo-planilha-baguncada.xlsx
sed -i 's|<title>Ledvia</title>|<title>Ledvia — envie a planilha</title>\n    <meta name="claude:search" content="Ledvia no navegador: envie a planilha financeira do cliente, do jeito que estiver, e receba painel, fechamento explicado, FP\&amp;A, impostos e cenários. Contas no motor; a IA lê e explica." />|' dist-local/index.html
echo "pronto: frontend/dist-local ($(du -sh dist-local | cut -f1))"
