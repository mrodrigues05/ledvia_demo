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

# Revisão do Lucro Presumido, do INSS e da comparação de regimes (demanda R2)

A mesma ideia para os itens 40 a 43 e 47 a 49. A conta e os casos foram gravados antes de abrir o motor.

```
BACKEND=caminho/do/backend python3 scripts/revisao/comparar_presumido.py                      # todos, cerca de 15 segundos
BACKEND=caminho/do/backend python3 scripts/revisao/comparar_presumido.py "acerto"             # um grupo, ou o id de um caso
HOJE=2028-01-15 BACKEND=caminho/do/backend python3 scripts/revisao/comparar_presumido.py      # com os meses de 2027 já fechados
```

- `presumido.py`: a conta. "Leitura" marca escolha nossa onde o texto não decide.
- `casos_presumido.py`: 442 casos fictícios, gerados na hora com semente fixa. Os 4 do grupo "depois do motor" vieram depois de ler o código.
- `comparar_presumido.py`: lança pela API e compara ao centavo (usa a porta 4981 e as chamadas de `comparar.py`).
- `relogio.c`: com `HOJE`, adianta o relógio só do servidor de teste. Sem isso, o acerto de dezembro e as janelas de 2027
  não aparecem, porque o mês ainda não terminou. Precisa do `cc`.

## Diferenças em 28/12/2026

Relógio de hoje: 293 iguais ao centavo, 138 só com arredondamento, 11 diferentes. Com `HOJE=2028-01-15`: 281, 141 e 20.

| Causa | Casos | Onde | Quem parece certo |
|---|---|---|---|
| Centavos: o sistema arredonda cada parte da base antes do imposto; a conta, só no fim (até 2 centavos no trimestre) | parte dos 138 e 141 | `motor/src/presumido.rs`, `vezes` e `repartir` | A regra não diz |
| DAS dos 12 meses até R$ 1,44 diferente: alíquota efetiva com 6 casas (já visto na R1) | o resto deles | `motor/src/simples.rs`, `aliquota_efetiva` | A conta |
| Informar só o pró-labore ou o salário troca a folha inteira do fator R e tira FGTS e INSS: o Anexo III virou V e o DAS subiu R$ 44.852,08 | 439 | `motor/src/comparar.rs`, `folha_informada` | A conta |
| "Vendas canceladas" não abate a receita (já visto na R1) | 184 | `motor/src/classificar.rs`, grupo das deduções | A conta |
| Só salários lançados: pró-labore vira zero, com aviso, e aponta o mais barato | 332 | `motor/src/comparar.rs`, `achou` | A conta (dado que falta não é zero) |
| Acerto do ano basta ter janeiro na base: um mês vazio no meio não impede | 442 | `motor/src/presumido.rs`, `tem_o_ano` | Duas leituras |
| Sem janeiro, a CSLL de 2026 acerta assim mesmo, porque só olha abril a dezembro | 154 | `motor/src/presumido.rs`, `tem_o_ano` | O sistema |
| Acerto maior que o imposto: `ajuste` mostra só o que coube; o total é igual (zero) | 124, 131 a 134, 158, 244 | `motor/src/presumido.rs` | Só forma de mostrar |
| Devolução maior que a venda: o mês (e o trimestre) aparece zerado, não negativo; o imposto é igual | 182, 183, 236 | `motor/src/presumido.rs`, `liquida` | Só forma de mostrar |
| Folha só informada: entra no fator R | 336 | `motor/src/comparar.rs`, `Contexto` | O sistema |
| Meses vazios no meio da janela contam e pagam INSS informado | 385 | `motor/src/comparar.rs`, `meses` | O sistema |
| Transporte de cargas no Anexo I aponta vencedor; passageiros no III fica a confirmar | 396, 397 | `motor/src/comparar.rs`, "não combinam" | Duas leituras |
| Salário zero informado dispensa RAT e terceiros | 441 | `motor/src/comparar.rs`, `precisa_encargos` | O sistema |
