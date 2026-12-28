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

## Como o Vigia usa

```bash
node scripts/regras/situacao.cjs                    # hoje
node scripts/regras/situacao.cjs --hoje=2027-03-01  # como estará em outra data
```

Ele começa pelas vencidas e pelas que vencem em 30 dias, pesquisa cada `gatilho` e atualiza as datas.
