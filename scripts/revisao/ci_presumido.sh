#!/usr/bin/env bash
# Roda comparar_presumido.py e exige zero diferença, de centavo inclusive (L4: as conhecidas foram
# fechadas no motor ou escolhidas como leitura nos itens 19-A, 40-B e 41-A da lista de regras).
#   BACKEND=caminho bash scripts/revisao/ci_presumido.sh
# HOJE vem do ambiente, como no script.
set -uo pipefail
saida=$(mktemp)
python3 "$(dirname "$0")/comparar_presumido.py" | tee "$saida"
total=$(grep -cE '^[0-9]+ casos em ' "$saida")
if [ "$total" != 1 ]; then
    echo "::error::comparar_presumido.py não chegou ao fim"
    exit 1
fi
ruins=$(grep -E '^[0-9]+ ' "$saida" | grep -vE '^[0-9]+ casos em ' | cut -d' ' -f1 | tr '\n' ' ')
if [ -n "$ruins" ]; then
    echo "::error::diferença na revisão do Presumido: $ruins"
    exit 1
fi
echo "Presumido sem diferenças (HOJE=${HOJE:-hoje})."
