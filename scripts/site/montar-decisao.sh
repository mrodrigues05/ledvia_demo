#!/usr/bin/env bash
# Monta a calculadora pública da decisão de março (site/decisao-de-marco):
# compila o motor enxuto (crate `decisao`) para WebAssembly e copia ao lado
# do index.html. A página é estática: abre de qualquer servidor de arquivos.
#   scripts/site/montar-decisao.sh            # compila e copia
#   python3 -m http.server -d site/decisao-de-marco 8090   # para abrir local
set -euo pipefail
raiz="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$raiz"
cargo build -p decisao --target wasm32-unknown-unknown --profile wasm
cp target/wasm32-unknown-unknown/wasm/decisao.wasm site/decisao-de-marco/decisao.wasm
bytes=$(wc -c < site/decisao-de-marco/decisao.wasm)
gz=$(gzip -9 -c site/decisao-de-marco/decisao.wasm | wc -c)
echo "site/decisao-de-marco/decisao.wasm: $bytes bytes ($gz com gzip)"
