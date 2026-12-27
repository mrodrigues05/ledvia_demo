# P8: tentar quebrar o que entrou na semana

**Como foi feito.** 70 empresas fictícias sorteadas (o sorteio se repete igual), com 12 meses cada,
passando por 29/02/2028 e pela virada do ano. Para cada uma, 4 meses e 2 datas de "hoje". Cada número
foi refeito somando os lançamentos gerados e comparado ao centavo. O teste ficou no repositório
(`dados/tests/numeros_refeitos.rs`, 20 empresas por padrão; `P8_EMPRESAS=70` roda todas). Mais uma
sonda pela API com dois escritórios e a mesma empresa, e a leitura do código de cada alvo.

**Grave** = número errado ou dado de outro escritório. As graves foram corrigidas na hora; as médias e baixas, depois (ver cada seção).

## Graves, corrigidas

| # | O que acontecia | Como repetir | Esperado | Correção |
|---|---|---|---|---|
| 1 | O estorno **somava** na linha da DRE, na tela, no PDF, no texto, no recibo e no planejamento. As linhas não fechavam com o resultado nem com a ponte. | Conta Vendas em receita bruta: venda de R$ 1.000 e devolução de R$ 100 (despesa). A linha mostrava R$ 1.100. | R$ 900 | `0531677` |
| 2 | Mês **aprovado trocava de número** sem revisão. | Mandar gerar de novo; enquanto a IA escreve, outra pessoa aprova. A geração gravava por cima. O mesmo com a edição do texto. | O aprovado fica como foi aprovado; quem chegou depois recebe um aviso. | `88944db` |
| 3 | Início do cliente dizia "revisado pelo seu contador" com os **números de agora**, diferentes do PDF aprovado. | Aprovar o mês e importar mais um lançamento nele. | O número aprovado, com aviso de que houve mudança. | `95e3e07` |
| 4 | **Balancete** com a conta no grupo errado, também no razão e na exportação para o Domínio. | Conta "Juros" na receita e "Juros" na despesa: as duas caíam no mesmo grupo. | Cada uma no seu grupo, igual à DRE. | `8d18636` |
| 5 | "**O mês se pagou em 02/11**" num mês que terminou com prejuízo. | Venda de bem de R$ 1.500 no dia 2, vendas de R$ 1.000 com insumo de R$ 2.000, aluguel de R$ 900: resultado de −R$ 400. | "O mês não se pagou" | `ac23582` |

As de número 1, 2, 4 e 5 têm teste que falhou antes e passou depois. Na 3 o teste é da função nova que
escolhe o número: a tela em si não foi aberta.

**Efeito nos dados de demonstração: nenhum.** A demo não tem estorno nem conta de mesmo nome em dois
grupos. Fechamento, dia a dia, balancete e planejamento das 4 empresas em 20 meses saíram idênticos,
byte a byte, antes e depois.

**Efeito em quem já usa.** Rascunho com estorno passa a "desatualizado" e pede para gerar de novo.
Mês já aprovado não muda; no Excel dele, a diferença aparece na linha "Estornos e lançamentos que
mudaram depois". A regra está nos itens 7, 34 e 37 de `docs/piloto/regras-para-validar.md`.

## Um critério só para o estorno

| Onde | Critério hoje | Conferido por |
|---|---|---|
| Tela do fechamento, PDF e texto | linha líquida (900); os três leem o mesmo `metricas.dre` | teste e leitura do código |
| Excel, aba DRE | linha líquida; a soma das linhas é o resultado | células refeitas |
| Recibo do número | total líquido; o estorno aparece negativo na lista | soma refeita |
| Ponte e "o que mudou" | líquido | soma refeita |
| Balancete | movimento líquido do grupo igual à linha da DRE | grupo a grupo |
| Planejamento e motor da página | leem a mesma linha da DRE | motor testado; planejamento, leitura do código |
| "Receita do mês" e "Despesa do mês" | por tipo: 1.000 e 100, sem abater | igual em resumo e Excel; o dia a dia mostra a receita sem estorno de gasto e a conta que leva de um número ao outro |
| Dia a dia | resultado igual; o estorno de gasto abate o gasto; a devolução em Vendas ainda aparece como custo variável | resultado refeito em 70 empresas; ver média 6 |
| DAS estimado e Notas fiscais | **não** abatem a devolução lançada em Vendas | ver média 5 |

## Médias

**Corrigidas depois deste relatório: todas, menos a 5**, que é decisão do contador (item 40 de
`docs/piloto/regras-para-validar.md`). A tabela mostra como era; o que mudou em cada uma vem logo abaixo.

| # | O que acontece | Como repetir | Esperado |
|---|---|---|---|
| 1 | "Copiar resumo" e "Copiar explicação para o cliente" de mês aberto **não dizem "prévia"**. É por aqui que o cliente pode receber um mês aberto sem o aviso. | Gerar o mês, não aprovar, copiar e colar. | Primeira linha com "Prévia, ainda não revisada pelo contador". |
| 2 | Aprova-se um rascunho que não é o da tela: a tela não envia qual versão mostrou. | Ana abre o mês; Bruno muda a base e gera de novo; Ana aprova sem recarregar. | Recusar e pedir para recarregar. |
| 3 | Excel de mês aprovado: a aba Resumo mostra "O que mudou" com os dados de agora, sem o aviso das outras abas. | Aprovar, importar mais um lançamento, baixar o Excel. | O mesmo aviso no Resumo. |
| 4 | O aviso "mudaram depois" só olha o resultado. | Aprovar e trocar o grupo de uma conta: o resultado é o mesmo, as linhas não. | Avisar também quando a linha muda. |
| 5 | DAS, Notas fiscais e comparação por CNAE usam regra própria: devolução lançada em Vendas não abate o DAS nem a receita da tela de Notas. | O caso da grave 1: DRE 900, base do DAS 1.000. | O contador decide se abate (item 40 das regras). |
| 6 | Dia a dia: estorno de compra conta como venda e muda o ritmo da projeção. O resultado do mês fecha. | Receita de R$ 50 em conta de custos. | Abater o custo. |
| 7 | "O que mudou" conta a devolução como mais uma venda. | 1 venda de 1.000 e 1 devolução de 100: "Mais vendas", 2 vendas, valor médio de R$ 450. | 1 venda e 1 devolução. |
| 8 | "Entradas" e "Saídas" do caixa incluem transferência entre contas da empresa. O saldo está certo. | R$ 900 de uma conta para outra, com data de pagamento. | Transferência fora das duas. |
| 9 | Tela Pagar do cliente usa os números de agora em mês aprovado, sem dizer que mudaram. | Aprovar, importar um lançamento, abrir Pagar. | O mesmo aviso do Início. |
| 10 | Reabrir o mês não cancela o e-mail "fechamento disponível" ainda na fila. | Aprovar e reabrir antes do envio. | Cancelar o que está pendente. |
| 11 | O checklist conta duplicidades e achados de outros meses como pendência deste. | Duplicidade em outubro, abrir novembro. | Só as do mês, ou dizer que são de outros. |
| 12 | No modo sem servidor (só no navegador), conta de mesmo nome nos dois lados ainda fica com um grupo só. | Planilha com "Juros" recebidos e pagos. | Um grupo para cada lado. |

No teste original só a média 7 foi vista rodando. Da 4 à 12 (menos a 5), cada uma foi repetida agora
com um teste que falhou antes da correção e passou depois. Todas se confirmaram.

| # | O que mudou | Commit |
|---|---|---|
| 4 | O aviso compara cada linha da DRE e o caixa, não só o resultado. Mês aprovado antes de o estorno abater a linha não dispara aviso à toa. | `ef3c791` |
| 6 | Estorno de gasto abate o gasto e não entra no ritmo de vendas. A tela mostra a conta que liga a receita do dia a dia à "Receita do mês". | `e8b4506` |
| 7 | Devolução não conta como venda e tem causa própria: "Mais devoluções". | `a494a0d` |
| 8 | Transferência entre contas da empresa fica fora de entradas e saídas; o saldo é o mesmo (migração 0066). | `c1eb047` |
| 9 | Em mês aprovado, Pagar mostra o número aprovado e avisa que a base mudou. | `a1de41b` |
| 10 | Reabrir o mês cancela o aviso que ainda não saiu. | `897ad3b` |
| 11 | O checklist conta só as duplicidades e os achados do próprio mês. | `3895dc2` |
| 12 | "Juros" recebidos e pagos ficam com um grupo cada, na planilha lida pelo servidor e pelo navegador. | `dc70ab1` |

**O que ficou de fora:**

- Média 5: aguarda o contador.
- A previsão de 13 semanas ainda conta a transferência entre contas. Só o caixa do mês foi corrigido.
- A devolução lançada em Vendas continua como custo variável no dia a dia.
- No modo sem servidor, planilha importada antes da correção 12 continua com um grupo só. É preciso trocar o grupo na tela ou importar de novo.
- Na planilha lida sem IA, conta com lançamento dos dois lados é classificada como despesa. Por isso "Vendas" com devolução cai em "não classificado" e pede o grupo no Plano de contas. Já era assim.
- "O que mudou" ainda junta contas de mesmo nome: "Juros" com R$ 30 recebidos e R$ 50 pagos aparece como um gasto de R$ 20, enquanto a DRE mostra os dois. A soma fecha.
- Valor fora do padrão e mês incompleto são conferidos só no último mês fechado. Nos outros meses, o checklist diz isso.

**Efeito na demonstração.** Fechamento, resumo, causas e dia a dia das 4 empresas em 20 meses saíram
idênticos. Só o checklist mudou (visto de junho a dezembro de 2026): a nota cancelada da Padaria (R$ 3.354,36) era pendência em todo mês e
agora só em novembro; a nota sem receita da Comercial Verde (R$ 18.400,00), só em outubro.

## Baixas

**As três foram corrigidas**, cada uma com teste que falhou antes. Nos textos das telas (React), a
troca do plural foi feita pela leitura do código, sem teste próprio.
- Plural errado: "1 lançamentos sem categoria", "1 vendas em janeiro", "(1 títulos)". Commit `dd70021`; as vendas, no `a494a0d`; "Outras 1 contas", junto deste relatório.
- Aviso de gasto: "Maior mês dos N anteriores" conta também os meses vazios. Commit `eb11ad2`.
- Balancete: "R$ 0,00 em transferências aguardam a conta certa" quando o saldo é de meses anteriores. Commit `7937fd3`.

## O que resistiu

| Alvo | O que foi tentado |
|---|---|
| Relatório em Excel | Total, soma das linhas, mês anterior, causas, lançamentos e quantidade refeitos a partir das células; `=1+1`, `+x`, `@y`, aspas, HTML e nome com mais de 700 letras ficaram como texto; mês vazio e tudo cancelado. |
| Resultado por dia | Dia, semana, quinzena e mês somam igual; mês completo fecha com a DRE; faixa e testes da projeção; texto da conta refeito. |
| Avisos do mês | 70 empresas: nenhum valor zerado ou negativo. O valor de cada aviso só foi conferido pelos testes que já existiam. |
| Resumo de revisão | Nenhum valor negativo nas 70 empresas; o resto pelos testes que já existiam. |
| Aprovação com pendências | Receita e despesa sem grupo iguais à soma direta; mês sem lançamento acusado; aprovar, reabrir e baixar de novo (volta a sair como prévia). |
| Ajuste desfeito | Todos os ajustes sugeridos na demo, feitos e desfeitos em 3 meses: os números voltaram iguais. |
| Dois escritórios, mesma empresa | Mesmo nome, CNPJ e planilha: 7 rotas testadas com o acesso do outro, todas "não encontrado". |
| Centavos e datas | De R$ 0,01 a R$ 90 bilhões por lançamento, último instante do mês, 29/02, virada do ano, vencidos. |
| Checklist, saúde dos dados, cadastro, marca | Leitura do código e testes que já existiam (mesma nota em duas fontes, troca de CNPJ, logo de outro escritório). Nenhuma grave achada; sem ataque novo além do acesso cruzado ao checklist. |

## O que não foi conferido

- Nenhuma tela foi aberta: nem claro, nem escuro, nem celular. O PDF não foi impresso; foi lido o código dele.
- Projeção: conferida a coerência das contas, não a qualidade da previsão.
- Velocidade com cliente grande não foi medida. As consultas da DRE continuam uma por mês, na mesma tabela de totais.
