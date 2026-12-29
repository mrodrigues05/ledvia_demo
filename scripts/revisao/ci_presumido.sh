#!/usr/bin/env bash
# Roda comparar_presumido.py e só falha em diferença nova: as de centavos (marcadas "(centavos)")
# passam, e as maiores só passam se o caso está na lista de conhecidas do README (tabela da R2).
#   BACKEND=caminho bash scripts/revisao/ci_presumido.sh "1 2 3"   # ids conhecidos, separados por espaço
# HOJE vem do ambiente, como no script. Ao corrigir um caso no motor, tire o id da lista no workflow.
set -uo pipefail
conhecidos=" ${1:-} "
saida=$(mktemp)
python3 "$(dirname "$0")/comparar_presumido.py" | tee "$saida"
total=$(grep -cE '^[0-9]+ casos em ' "$saida")
if [ "$total" != 1 ]; then
    echo "::error::comparar_presumido.py não chegou ao fim"
    exit 1
fi
novos=""
for id in $(grep -E '^[0-9]+ ' "$saida" | grep -vE '^[0-9]+ casos em |^[0-9]+ \(centavos\) ' | cut -d' ' -f1); do
    case "$conhecidos" in *" $id "*) ;; *) novos="$novos $id" ;; esac
done
if [ -n "$novos" ]; then
    echo "::error::diferença maior que centavos fora das conhecidas:$novos"
    exit 1
fi
echo "Só diferenças de centavos ou já conhecidas (HOJE=${HOJE:-hoje})."
