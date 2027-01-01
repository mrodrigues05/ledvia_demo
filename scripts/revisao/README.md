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

## V7 (29/12/2026): tabelas conferidas no texto oficial

As tabelas de `das.py` foram conferidas número a número na compilação da LC 123/2006 aberta no Senado. A Res. CGSN
196/2026, lida no Diário Oficial, deixa a 6ª faixa de 2027 e 2028 com a nominal 0,1 ponto menor: `das.py` passou a
aplicar isso e entraram 8 casos (372 a 379, grupo "6ª faixa 2027"), com 2026-12 e 2029-01 de controle. Os 371 casos
antigos não mudaram.

## V8 (30/12/2026): divergências da V7 corrigidas

`das.py` mudou só pelo texto que a V7 leu (Res. CGSN 140/2018): o saldo de devolução maior que a venda abate os
meses seguintes (art. 17, II) e o RBT12 acima de R$ 4,8 milhões usa a última faixa quando a receita do ano até o mês
está dentro do limite (art. 22, § 5º); com o ano acima, continua a recusa. Mudaram 8 esperados antigos: 7 "um
centavo acima da faixa 6" ou "acima do teto" com o ano dentro do limite (018, 038, 039, 058, 078, 079 e 098) e o 161
(mês seguinte ao da devolução maior que a venda). Entraram 16 casos (380 a 395): ano dentro e fora do limite, saldo
de devolução e a devolução de 2027 com venda de 2026, que não muda a conta e pede o aviso "Olhe aqui" (`comparar.py`
confere o aviso quando o caso traz `"aviso"`). Resultado: 395 casos, 395 iguais.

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

## Tabela de partilha de 2027 e 2028 (demanda V9, 31/12/2026)

410 casos, 410 iguais em tudo. `das.py` ganhou `PARTILHA_2027`, digitada da Res. CGSN 196/2026 (DOU), do Anexo V da
199/2026 e dos Anexos XVIII a XXII da LC 214 (Senado), na ordem das colunas de cada anexo, e `reforma(caso)`: a fatia de
CBS + IBS dentro do DAS de 12 meses com a alíquota de março de 2027, com a sobra do ISS no teto de 5% passada aos outros
tributos (LC 123, art. 18, § 1º-B, I). Caso com `"reforma": true` compara a faixa, o DAS de 12 meses e o valor no DAS
com a rota `/clientes/{id}/reforma` (`comparar.py`).

- 15 casos novos (396 a 410, "partilha 2027"): os 5 anexos, faixas 1 a 6, e o ISS no teto nos Anexos III e IV.
- Res. CGSN 200/2026 (art. 1º, § 1º, III): janeiro e fevereiro de 2027 seguem a tabela de 2026. A 6ª faixa 0,1 ponto
  menor agora vale de 03/2027 a 12/2028; os casos 374 e 375 (6ª faixa em 01/2027) passaram a esperar R$ 35.000,00 e
  R$ 61.500,00.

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

## Diferenças em 29/12/2026 (L4)

Relógio de hoje e `HOJE=2028-01-15`: 442 iguais ao centavo, nos dois. `ci_presumido.sh` agora exige zero.

Como as 8 + 17 conhecidas e as 75 de centavos fecharam:

| Causa | Casos | O que mudou |
|---|---|---|
| Centavos de arredondamento | 75 e 78 | Leitura nova, item 40-B: cada valor em R$ que a conta mostra vai ao centavo antes da linha seguinte (como no DARF). A conta (`presumido.py`) passou a fazer assim; o motor já fazia |
| Acerto do ano com mês vazio no meio; CSLL de 2026 sem janeiro | 442, 154 | Leitura, item 41-A: basta haver lançamento desde o começo do período que conta. A conta seguiu o sistema |
| Acerto maior que o imposto | 124, 131 a 134, 158, 244 | O ajuste mostrado é o que coube; a conta seguiu o sistema (o total já era igual) |
| Devolução maior que a venda | 182, 183, 236 | A receita aparece em zero, como a base; a conta seguiu o sistema (o imposto já era igual) |
| Folha só informada no fator R | 336 | Leitura, item 19-A: o informado troca a conta dele também no fator R; a conta seguiu o sistema |
| Meses vazios no meio da janela | 385 | A janela não pula mês vazio; a conta seguiu o sistema |
| Transporte de cargas no Anexo I / passageiros no III | 396, 397 | O motor mudou: transporte sempre fica a confirmar, porque no Simples ele vai ao Anexo III sem ISS e com o ICMS do Anexo I (LC 123, art. 18, § 5º-E), troca que a conta do DAS não faz |
| Salário zero informado e RAT em branco | 441 | Salário zero dispensa RAT e terceiros; a conta seguiu o sistema |

Atenção: nas linhas "a conta seguiu o sistema" a escolha é nossa, não da lei. Estão na lista do contador.

# Revisão da DRE e do balancete (demanda R3)

A DRE do mês e o balancete refeitos dos lançamentos brutos, só pelos itens 1 a 7 de `docs/piloto/regras-para-validar.md`.

```
BACKEND=caminho/do/backend python3 -I scripts/revisao/comparar_resultado.py      # cerca de 1 segundo
```

- `resultado.py`: a empresa fictícia (106 linhas, 11/2025 a 03/2026, semente fixa: vendas a prazo, pagas a mais e a menos,
  transferência entre bancos, aporte, estornos, vendas e compras canceladas, despesa sem conta bancária e sem categoria) e a conta:
  DRE por grupo, receita e despesa por tipo, resultado; partidas por conta, saldo anterior, débitos, créditos e saldo final,
  com a virada do ano em Lucros ou prejuízos acumulados.
- `comparar_resultado.py`: lança a planilha pela API (porta 4996), reclassifica o reembolso lançado no Aluguel (a devolução em Vendas vai sozinha para as deduções, M5), gera o fechamento
  de cada mês e compara ao centavo: grupo de cada conta, linhas da DRE, cada conta analítica do balancete, sintética = soma
  das filhas, débitos = créditos e ativo = passivo + PL + resultado.

## Diferenças em 29/12/2026

M5 (29/12/2026): as duas abaixo foram resolvidas. Juros e descontos saem título a título também no balancete pelo resumo
(`agregado_contabil` guarda os pagos a menos à parte, migração 0081), e a devolução lançada em Vendas vai para as deduções.
`comparar_resultado.py`: 0 diferenças.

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

`.github/workflows/revisao.yml` compila o servidor (debug, com cache) e roda os quatro a cada push na main e PR que mexa
em `motor/`, `dados/`, `backend/` ou `scripts/revisao/`. O DAS precisa dar 371 iguais. O Presumido roda com `HOJE`
fixo (29/12/2026 e 15/01/2028) por `ci_presumido.sh`, que falha em qualquer diferença, de centavo inclusive. DRE e balancete estão com `continue-on-error`
até as 5 linhas conhecidas serem corrigidas.

# Revisão do caixa de 13 semanas (demanda R4)

O caixa das próximas 13 semanas refeito dos dados brutos, pela regra escrita no começo de `motor/src/caixa.rs` e nas
`hipoteses` da tela (a conta não copia o código), e comparado semana a semana ao centavo: início e fim, saldo inicial,
entradas, saídas, saldo final, saldo de partida, pior momento (semana e valor), 1ª semana negativa, falta e duvidosos.

```
BACKEND=caminho/do/backend python3 -I scripts/revisao/comparar_caixa.py      # cerca de 1 segundo
```

- `caixa.py`: a empresa fictícia e a conta. Duas contas bancárias por OFX com saldo inicial, data base 28/12/2026 (último
  dia do extrato; por isso o relógio não importa e `HOJE` não é preciso), vendas de balcão lançadas por quinzena (espalhadas
  por dia), aluguel, energia e folha mensais, insumos e serviços frequentes, cliente que atrasa 3 dias, a receber vencido há 10
  e há 48 dias, título depois do horizonte, aluguel em aberto que cobre o mensal de janeiro, e transferência de R$ 5.000,00
  de Alfa para Beta todo dia 17 (no extrato e na planilha, os dois lados).
- `comparar_caixa.py`: lança três empresas pela API (porta 4992): a completa, a mesma sem as transferências e a mínima.
  No GitHub Actions o passo cobra o resultado (sem `continue-on-error`).

## Diferenças em 29/12/2026

**Corrigido (M7):** a transferência (os dois lados, pagos e em aberto; conta fora da DRE com "transfer" no nome) sai da
previsão no motor (`prever`, campo `transferencia`); `dados` e o navegador marcam. As três empresas dão 0 diferenças.
Histórico abaixo.

Sem as transferências: igual em tudo, inclusive o pior momento (semana 10, R$ -5.164,92). Com elas, 44 e 43 diferenças, uma causa:

| Causa | Onde aparece | Quem parece certo |
|---|---|---|
| A transferência entre contas próprias entra no caixa. O lado da saída vira conta mensal (−R$ 5.000,00 no dia 17) e o lado da entrada, sem cliente e uma vez por mês, vira "receita lançada somada", espalhada a R$ 166,67 por dia. O total das 13 semanas sobe R$ 166,67 e cada semana sai torta | Completa: pior momento R$ -3.498,25 em vez de R$ -5.164,92 (a falta parece R$ 1.666,67 menor) e 1ª semana negativa 8 em vez de 7. Mínima: saldo que não muda (R$ 14.769,55) vira serra de R$ 13.269,55 a R$ 17.936,22. A tela ainda mostra "Transferência entre contas" como hipótese de venda | A conta: transferência não muda o caixa total |

Caso mínimo: contas Alfa (saldo inicial 12.000,00) e Beta (3.000,00) por OFX até 28/12/2026, com 5.000,00 saindo de Alfa e
entrando em Beta em 17/10, 17/11 e 17/12, e a planilha `Data;Vencimento;Pagamento;Descrição;Categoria;Tipo;Valor;Situação;Cliente`
com, em cada um desses dias, `2026-12-17;;2026-12-17;Transf. Alfa para Beta;Transferência entre contas;despesa;5000,00;Pago;` e a
mesma linha com `receita`. Esperado: saldo de R$ 14.769,55 nas 13 semanas. O sistema dá +R$ 1.166,67 por semana e −R$ 5.000,00
nas semanas 3, 8 e 12. Onde: `dados/src/caixa.rs` (`entrada`) passa ao motor os pagos e os abertos sem tirar a transferência,
e `motor/src/caixa.rs` (`prever`) não a separa. O motor não foi mexido.

Leituras nossas que bateram com o sistema: semana a partir do dia seguinte ao extrato; atraso pela mediana do cliente; vencido
a receber há até 30 dias na 1ª semana e há mais, fora; pagar vencido na 1ª semana; mensal no dia mediano, coberto por título
a até 10 dias; frequente pela média dos 90 dias a partir do prazo típico; receita somada arredondada no acumulado.
