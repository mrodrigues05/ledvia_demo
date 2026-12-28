# Revisão do DAS (demanda R1)

O DAS do Simples refeito só pelo texto da regra, sem ver o motor, e comparado com o que o sistema devolve.

```
python3 scripts/revisao/casos.py                                     # refaz casos.json
BACKEND=caminho/do/backend python3 scripts/revisao/comparar.py       # todos os casos, menos de 1 minuto
BACKEND=caminho/do/backend python3 scripts/revisao/comparar.py "fator R"   # um grupo, ou o id de um caso
```

`FRONTEND_DIST` aponta para um `frontend/dist` já montado e `PORT` troca a porta (4951). Só usa a
biblioteca padrão do Python. O servidor sobe em banco novo, sem IA, e é encerrado no fim. Sai com 1 se há diferença.

- `das.py`: a conta, em centavos inteiros e frações. O começo diz quais tabelas foram confirmadas.
- `casos.py` e `casos.json`: 350 casos fictícios. `esperado` segue os itens 19, 32 e 33 de
  `docs/piloto/regras-para-validar.md`; `esperado_lei` só aparece quando a lei, como a lemos, dá outro valor.
- `comparar.py`: lança os casos pela API (planilha e notas em XML) e compara ao centavo.

## Diferenças conhecidas em 28/12/2026 (140 casos)

| Causa | Casos | Onde |
|---|---|---|
| Alíquota efetiva arredondada em 6 casas antes de multiplicar (até R$ 0,20), e centavo da repartição | 110 | `motor/src/simples.rs`, `aliquota_efetiva`; `motor/src/segregacao.rs`, `repartir` |
| RBT12 acima de R$ 4,8 milhões: o sistema recusa a conta | 15 | `motor/src/simples.rs`, `calcular` |
| Fator R arredondado em 4 casas: de 27,995% a 28% passa para o Anexo III | 9 | `motor/src/simples.rs`, `calcular` |
| Fator R quando ainda não havia receita antes do mês | 2 | `motor/src/simples.rs`, `calcular` |
| "Venda cancelada" não abate a receita | 3 | `motor/src/classificar.rs`, grupo das deduções |
| Sem folha: razão 0,00 em vez de 0,01 (o DAS é igual) | 1 | `motor/src/simples.rs`, `calcular` |

Para virar teste de CI (demanda R5), decidir antes o arredondamento da alíquota: ele responde pela maior parte das diferenças.
