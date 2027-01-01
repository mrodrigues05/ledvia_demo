# Fonte e validade das regras

`regras.json` tem uma entrada para cada regra de [regras-para-validar.md](../piloto/regras-para-validar.md):
de onde ela veio, se alguém conferiu e até quando dá para usar sem olhar de novo. O texto da regra
continua só no documento.

## Campos

| Campo | O que é |
|---|---|
| `tipo` | `lei` (lei ou norma do governo), `contabil` (prática contábil), `arquivo` (leiaute ou código de arquivo de terceiros), `metodo` (escolha nossa) |
| `onde` | Arquivos do código que aplicam a regra |
| `fontes` | `oficial`: texto aberto no site oficial. `secundaria`: página de terceiro aberta. `resumo_de_busca`: ninguém abriu a página, mesmo que o link seja do governo |
| `situacao` | `conferida`, `a_confirmar` ou `nao_se_aplica` (só para método nosso) |
| `conferida_em` | Dia em que alguém abriu a fonte e comparou com a regra. Vazio enquanto não for conferida |
| `pesquisada_em` | Última vez que a fonte foi procurada. Não quer dizer conferida |
| `vale_ate` | Último dia em que a regra serve sem revisão. Se for vazio, `motivo_sem_validade` diz por quê |
| `gatilho` | O que faria a regra mudar |
| `observacao` | Dúvida ou fonte que contraria a regra |

## Como atualizar

1. Regra nova no documento: crie a entrada com o mesmo número. O teste falha enquanto faltar.
2. Abriu a fonte e ela confirma a regra: troque o `tipo` da fonte, preencha `conferida_em`, mude para `conferida` e ajuste `vale_ate`.
3. A fonte contraria a regra: não mude o cálculo. Escreva em `observacao`, abra uma demanda no quadro e pergunte ao contador.

O teste é `frontend/src/regras.test.ts` e roda no `npm test`. Regra vencida não quebra o teste.

## O selo de regra vencida

O selo olha o caso do valor, não só a data de hoje. Cada tela passa a competência do valor que mostra
(`frontend/src/validade.ts`, `avisoDaRegra`). Com `vale_ate` = V, período do valor de `início` a `fim`:

1. **Coberto**: `fim < V` (o período acabou antes de V). Nunca tem selo, mesmo com hoje depois de V. Ex.: DAS de
   12/2026 visto em fevereiro de 2027, regra 19 com V = 31/01/2027. Na conta: "venceu em 31/01/2027, mas cobre 12/2026".
2. Não coberto (`fim ≥ V`): selo se **hoje > V** ("regra vencida") ou se **`início > V`** ("fora da validade": a
   regra ainda vale hoje, mas não para aquele período, como uma simulação de 2028). O mês que termina no próprio V
   não é coberto: o DAS de 01/2027 é apurado em fevereiro, com a regra já vencida.
3. Sem competência (página de fórmulas), vale o mês de hoje: o mesmo que só olhar a data.
4. **Por resultado**: regra em `motor::regras::POR_RESULTADO` (a 19: 6ª faixa em 2027 e 2028 e indústria no
   Anexo II de 2027 em diante; a 44: devolução de venda no mês ou nos 12 meses do RBT12) só ganha o selo quando o
   resultado traz o número em `regras_afetadas` (o DAS e a comparação de regimes, que junta os meses). A tela que
   não recebe o resultado põe o selo para todos. As outras regras, que mudam
   para todos, valem para todos. Ao renovar a 19, ou se a dúvida passar a valer para todos, tirar a regra da lista.

Competência de cada tela: DAS e portal (Pagar) → a do DAS, com `regras_afetadas`; Presumido → o trimestre;
comparação de 12 meses → o último mês da janela, com `regras_afetadas`; reforma (simulador) → o ano das alíquotas; receitas separadas →
do primeiro ao último mês com nota (o mês, no "ver a conta"); oportunidade → a sua competência. A decisão de
março (`DecisaoReforma`) segue sem competência: a validade das regras 22 e 23 já é a véspera da janela.

O cliente final não vê a regra: no lugar do selo, "estimativa, em revisão pelo escritório".

## Como o Vigia usa

```bash
node scripts/regras/situacao.cjs                    # hoje
node scripts/regras/situacao.cjs --hoje=2027-03-01  # como estará em outra data
```

Ele começa pelas vencidas e pelas que vencem em 30 dias, pesquisa cada `gatilho` e atualiza as datas.

Vigia semanal da lei (o que mudou nas fontes oficiais e como ler o relatório): [vigia.md](vigia.md).
