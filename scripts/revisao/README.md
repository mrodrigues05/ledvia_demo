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

## Resultado em 28/12/2026, depois da correção do motor (M1)

371 casos, 371 iguais em tudo. Antes da correção eram 350 casos com 140 diferenças: alíquota efetiva arredondada em 6
casas (110), recusa acima de R$ 4,8 milhões (15), fator R arredondado em vez de cortado (9), primeiro mês do fator R (2),
"Venda cancelada" (3) e receita sem folha (1). Todas foram corrigidas no motor, menos a recusa, que virou regra.

O que mudou aqui, só porque a **regra** mudou ou ficou clara (item 19), nunca para copiar o motor:

- De 01/2027 em diante a janela termina um mês antes, e o 1º e o 2º mês de atividade ficam na 1ª faixa com fator R de 0,28.
  A leitura "lei" já tinha a janela.
- Empresa que já vendia no começo da janela usa a soma dos 12 meses, como a leitura "lei" já fazia.
- Acima de R$ 4,8 milhões o esperado é a recusa que diz o limite (`"recusado": true`).
- 21 casos novos (351 a 371): empresa nova em 2027, dezembro de 2026 alto e empresa antiga com meses vazios.

O corte do fator R, o 0,28, o 0,01, a "venda cancelada" e o arredondamento só no fim já estavam na conta antes da correção.

`esperado_lei` ainda difere em 4 casos (136, 150, 356 e 363): empresa nova com mês vazio depois da abertura. A lei divide
por todos os meses desde a abertura; o sistema não guarda essa data, usa só os meses com receita e avisa.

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

Relógio de hoje: 359 iguais ao centavo, 75 só com arredondamento, 8 diferentes. Com `HOJE=2028-01-15`: 347, 78 e 17.
Antes da correção M1 eram 293, 138 e 11; e 281, 141 e 20. Corrigidos: alíquota do DAS com 6 casas, 184 ("Vendas
canceladas"), 439 (o informado agora troca só a própria conta da folha) e 332 (pró-labore que falta não é zero).

| Causa | Casos | Onde | Quem parece certo |
|---|---|---|---|
| Centavos: o sistema arredonda cada parte da base antes do imposto; a conta, só no fim (até 2 centavos no trimestre) | 75 e 78 | `motor/src/presumido.rs`, `vezes` e `repartir` | A regra não diz |
| Acerto do ano basta ter janeiro na base: um mês vazio no meio não impede | 442 | `motor/src/presumido.rs`, `tem_o_ano` | Duas leituras |
| Sem janeiro, a CSLL de 2026 acerta assim mesmo, porque só olha abril a dezembro | 154 | `motor/src/presumido.rs`, `tem_o_ano` | O sistema |
| Acerto maior que o imposto: `ajuste` mostra só o que coube; o total é igual (zero) | 124, 131 a 134, 158, 244 | `motor/src/presumido.rs` | Só forma de mostrar |
| Devolução maior que a venda: o mês (e o trimestre) aparece zerado, não negativo; o imposto é igual | 182, 183, 236 | `motor/src/presumido.rs`, `liquida` | Só forma de mostrar |
| Folha só informada: entra no fator R | 336 | `motor/src/comparar.rs`, `Contexto` | O sistema |
| Meses vazios no meio da janela contam e pagam INSS informado | 385 | `motor/src/comparar.rs`, `meses` | O sistema |
| Transporte de cargas no Anexo I aponta vencedor; passageiros no III fica a confirmar | 396, 397 | `motor/src/comparar.rs`, "não combinam" | Duas leituras |
| Salário zero informado dispensa RAT e terceiros | 441 | `motor/src/comparar.rs`, `precisa_encargos` | O sistema |

# Revisão da DRE e do balancete (demanda R3)

A DRE do mês e o balancete refeitos dos lançamentos brutos, só pelos itens 1 a 7 de `docs/piloto/regras-para-validar.md`.

```
BACKEND=caminho/do/backend python3 -I scripts/revisao/comparar_resultado.py      # cerca de 1 segundo
```

- `resultado.py`: a empresa fictícia (106 linhas, 11/2025 a 03/2026, semente fixa: vendas a prazo, pagas a mais e a menos,
  transferência entre bancos, aporte, estornos, vendas e compras canceladas, despesa sem conta bancária e sem categoria) e a conta:
  DRE por grupo, receita e despesa por tipo, resultado; partidas por conta, saldo anterior, débitos, créditos e saldo final,
  com a virada do ano em Lucros ou prejuízos acumulados.
- `comparar_resultado.py`: lança a planilha pela API (porta 4996), reclassifica as duas contas de estorno, gera o fechamento
  de cada mês e compara ao centavo: grupo de cada conta, linhas da DRE, cada conta analítica do balancete, sintética = soma
  das filhas, débitos = créditos e ativo = passivo + PL + resultado.

## Diferenças em 29/12/2026

DRE: 5 meses iguais ao centavo. Balancete: igual em tudo, menos 5 linhas, todas com uma causa:

| Causa | Onde aparece | Quem parece certo |
|---|---|---|
| Juros e descontos da liquidação somados entre títulos: dois títulos da **mesma conta de resultado e do mesmo banco** no mês, um recebido a mais e outro a menos, viram só o saldo líquido. Juros recebidos some e Descontos concedidos fica menor; débitos e créditos do mês ficam R$ 21,23 menores | 11/2025 e o saldo anterior de 12/2025: Juros e acréscimos recebidos (0 em vez de 21,23) e Descontos concedidos (6,34 em vez de 27,57) | A conta: o item 2 fala de cada título. O resultado é o mesmo; o que muda é a linha |

Caso mínimo (planilha, um cliente): `2025-11-10;2025-11-15;L4;Vendas;receita;5589,27;5561,70;Pago;Banco Alfa` e
`2025-11-10;2025-11-13;L5;Vendas;receita;792,10;813,33;Pago;Banco Alfa` (colunas Data;Pagamento;Descrição;Categoria;Tipo;
Valor;Valor pago;Situação;Conta). Esperado: D Descontos concedidos 27,57 e C Juros e acréscimos recebidos 21,23. O sistema dá só
D Descontos concedidos 6,34. Com outra categoria ou outro banco num dos dois, sai certo. O mesmo vale no lado das despesas,
pelo jeito; não foi isolado. O motor não foi mexido.

Pergunta (não é erro de conta): o item 7 diz que a devolução de 100 "lançada em Vendas" dá receita bruta de 900. Na planilha,
uma despesa na categoria Vendas vira outra conta, "Vendas" do lado das despesas, que cai em Despesas a classificar; a receita
bruta fica 1.000 até o contador pôr essa conta em Receita bruta. Por isso o teste reclassifica as contas de estorno antes de
comparar. Confirmar se o estorno deve ser reconhecido sozinho.

Leituras nossas que bateram com o sistema: a DRE do fechamento não leva juros e descontos da liquidação (o balancete leva);
transferências e aportes ficam fora da DRE e também dos totais "Receita do mês" e "Despesa do mês"; título cancelado não entra.

# No GitHub Actions (demanda R5)

`.github/workflows/revisao.yml` compila o servidor (debug, com cache) e roda os três a cada push na main e PR que mexa
em `motor/`, `dados/`, `backend/` ou `scripts/revisao/`. O DAS precisa dar 371 iguais. O Presumido roda com `HOJE`
fixo (29/12/2026 e 15/01/2028) por `ci_presumido.sh`: passa diferença de centavos e as maiores da tabela acima, e falha
em qualquer outra; ao corrigir um caso, tire o id da lista no workflow. DRE e balancete estão com `continue-on-error`
até as 5 linhas conhecidas serem corrigidas.
