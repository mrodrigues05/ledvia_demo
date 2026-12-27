# Dois níveis de preço: hipótese para testar com três escritórios

> 27/12/2026. **Nada aqui muda a proposta atual.** Os preços são hipóteses, não oferta. As contas saem de
> [`precos-dois-niveis.py`](precos-dois-niveis.py): mude os valores lá e rode com `--gravar`.

## 1. O que cada nível dá

- **Carteira:** veja todas as suas empresas numa lista: o que está errado nos dados, o que saiu do normal no mês e
  onde há dinheiro a buscar, com a conta.
- **Cliente com relatório:** tudo da carteira, mais o fechamento do mês revisado por você e o relatório em PDF e
  Excel com o nome e o logo do seu escritório.

Tudo isso já existe no produto. **O que não existe:** separar as telas por nível e cobrar. O sistema já lista os
clientes fechados no período, que serve para cobrar o nível maior; a contagem da carteira seria à mão.

## 2. A conta para 30, 100 e 300 empresas

No piloto o escritório paga zero. Depois, a proposta fala em preço por cliente fechado, **sem dizer o valor**.
Para comparar, supomos um. O nível com relatório tem o mesmo preço de hoje de propósito: assim o teste
muda uma coisa só, cobrar ou não pelas empresas sem fechamento.

<!-- conta:precos -->
- **Preços (hipótese):** R$ 30,00 por cliente fechado hoje; R$ 3,00 por empresa na carteira; R$ 30,00 por empresa com relatório, já com a carteira.
- **Tempo poupado por fechamento (hipótese):** 120 min × 40% (a meta do piloto) × R$ 50,00 por hora da equipe = R$ 40,00.
- **O que o escritório cobraria do cliente final (hipótese, sem base ainda):** R$ 100,00 por mês.
<!-- fim -->

Valores por mês, com a carteira inteira contratada. A última coluna não conta o tempo poupado.

<!-- conta:escritorios -->
| Empresas | Com relatório | Hoje | Dois níveis | Diferença | Clientes a R$ 100 que cobrem a conta |
|---|---|---|---|---|---|
| 30 | 3 (10%) | R$ 90 | R$ 171 | +R$ 81 | 2 de 3 |
| 30 | 9 (30%) | R$ 270 | R$ 333 | +R$ 63 | 4 de 9 |
| 30 | 18 (60%) | R$ 540 | R$ 576 | +R$ 36 | 6 de 18 |
| 100 | 10 (10%) | R$ 300 | R$ 570 | +R$ 270 | 6 de 10 |
| 100 | 30 (30%) | R$ 900 | R$ 1.110 | +R$ 210 | 12 de 30 |
| 100 | 60 (60%) | R$ 1.800 | R$ 1.920 | +R$ 120 | 20 de 60 |
| 300 | 30 (10%) | R$ 900 | R$ 1.710 | +R$ 810 | 18 de 30 |
| 300 | 90 (30%) | R$ 2.700 | R$ 3.330 | +R$ 630 | 34 de 90 |
| 300 | 180 (60%) | R$ 5.400 | R$ 5.760 | +R$ 360 | 58 de 180 |
<!-- fim -->

<!-- conta:fathom -->
Referência: a [Fathom](https://www.fathomhq.com/pricing) cobra US$ 67 por mês até 100 empresas para olhar a carteira (US$ 0,67 por empresa, se usar todas) e US$ 450 por 25 empresas no plano completo (US$ 18,00 cada). Com o dólar a R$ 5,50, valor fixo do nosso sistema e não a cotação do dia, dá cerca de R$ 3,69 e R$ 99,00. É outro mercado.
<!-- fim -->

## 3. Quanto cada empresa custa para nós

O sistema registra o custo de cada chamada à IA, mas ainda não há uso real de escritório para ler ali.

<!-- conta:custo -->
| Item | Por empresa no mês | Situação |
|---|---|---|
| Avisos, saúde dos dados e oportunidades | sem chamada à IA | conferido no código |
| Texto do fechamento | R$ 0,40; R$ 0,79 se a IA precisar refazer | **estimativa**, não medido: 1% a 3% do nível com relatório |
| Cada pergunta ao assistente | R$ 0,55 a R$ 1,65 | **estimativa**, não medido: 18% a 55% do nível carteira |
| Leitura de planilha nova pela IA | não medido | acontece na entrada dos dados, nos dois níveis |
| Servidor, cópias, e-mail e WhatsApp; nosso tempo de atendimento | não medido | o atendimento pode ser o maior custo do nível barato |

**Atenção:** a geração automática faz o rascunho de **todas** as empresas, sem separar nível. Ligada para uma empresa que só paga a carteira, custaria R$ 0,40 de R$ 3,00 (13%). A meta do [plano de lançamento](../PLANO-LANCAMENTO.md) é ficar abaixo de 5% do preço.
<!-- fim -->

## 4. Quando os dois níveis são piores que o preço atual

**Para nós**

<!-- conta:nos -->
- **O escritório troca relatório por carteira.** Com 100 empresas e 30 fechadas, hoje entrariam R$ 900. Nos dois níveis, é preciso manter pelo menos 23 com relatório para não perder.
<!-- fim -->
- **Empresas demais, dinheiro de menos.** Cada empresa da carteira precisa de dados entrando todo mês. Se isso
  pedir a nossa ajuda, o nível barato dá prejuízo.
- **Perdemos um argumento.** "Só paga pelo cliente fechado" é simples. E a lista de oportunidades
  é hoje a nossa entrada grátis.

**Para o escritório**

- **Com os mesmos fechamentos, paga sempre mais** (nesta hipótese de preço). A diferença é a carteira.
<!-- conta:escritorio -->
- **O nível barato não encurta o fechamento.** Só se paga se poupar 3,6 minutos por empresa por mês, ou se o que ele mostra virar dinheiro.
- **Quase ninguém paga pelo relatório.** Sobra só o tempo poupado, e a carteira vira despesa fixa: R$ 900 por mês com 300 empresas, antes do primeiro relatório.
<!-- fim -->
- **Faltam dados.** Sem extrato, notas ou planilha em dia, a empresa aparece na lista sem nada útil.

## 5. Perguntas para os três escritórios

Um escritório de cada tamanho, se der. Perguntar nesta ordem e só mostrar os nossos valores na 7.

| # | Pergunta | O que a resposta nos faz decidir |
|---|---|---|
| 1 | No mês passado, o que vocês fizeram pelas empresas que não pediram nada? | Gastam horas olhando: a carteira tem valor. Não olham nem sentem falta: não cobrar por ela |
| 2 | Neste ano, algum problema de cliente apareceu tarde? Se sim, o que aconteceu? | Caso com custo: começar pelos avisos. Nenhum caso: a carteira perde força |
| 3 | De quantas empresas vocês têm extrato, notas ou planilha todo mês? | É a carteira que dá para cobrar. Se for pequena, um preço só |
| 4 | O que cada cliente recebe de vocês no fim do mês? Quanto tempo leva? | Dá o percentual real da tabela. Ninguém recebe relatório: falta provar o nível maior |
| 5 | Vocês cobram por algo além do honorário? De quem e quanto? | Troca a nossa hipótese por um valor real. Nunca cobraram: contar só o tempo poupado |
| 6 | Como vocês pagam os sistemas de hoje? O que funciona e o que não funciona? | Escolhe a forma: por empresa ou faixa por tamanho |
| 7 | (Mostrar as duas formas com valores, trocando a ordem a cada conversa.) O que fariam com cada uma? Quais empresas entrariam? | Conta as empresas em cada nível. Se tiram empresas do relatório, os dois níveis nos fazem mal |

**Régua, combinada antes:** seguir para um piloto pago com dois níveis só se, em **dois dos três**, a carteira tiver um uso
real (1 ou 2), os dados chegarem (3) e o número de empresas com relatório não cair (7). Senão, fica um preço só.
Três conversas são um sinal, não uma prova.

## 6. Recomendação

**Testar nas conversas e manter a proposta como está.** Perguntar custa pouco, e a carteira pode trazer receita das
empresas que não fecham o mês. Faltam três respostas: se o escritório paga só para olhar, quantos clientes finais
pagam pelo relatório e quanto custa manter os dados em dia. Antes de cobrar a carteira, medir esse custo e deixar o
rascunho automático e o assistente fora dela, ou com limite.

**O fundador decide:** os valores da pergunta 7, os três escritórios e se as oportunidades seguem grátis na entrada.
