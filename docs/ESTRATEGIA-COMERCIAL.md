# Estratégia comercial e página pública

> 25/12/2026. Feita a partir das páginas dos concorrentes como estão indexadas na busca (os sites
> não abrem direto deste ambiente) e de [`PESQUISA-MERCADO.md`](PESQUISA-MERCADO.md). Todo número
> de concorrente abaixo é declarado pela própria empresa, sem verificação independente.

## 1. O que os grandes mostram nas páginas

| Quem | Promessa do topo | Prova | Chamada | Preço |
|---|---|---|---|---|
| **Domínio** (Thomson Reuters) | "Solução líder em inteligência contábil" | Mais de 50 mil escritórios | Falar com consultor | Planos One, Pro e Max; o módulo da reforma só no Max |
| **Conta Azul** (contadores) | Plataforma grátis para o escritório | Integra com Domínio, SCI e Alterdata | Programa de parceria | Licença por cliente, de R$ 129,90 a R$ 199,90/mês no nível Bronze, com desconto por nível |
| **Nibo** | Obrigações, documentos e WhatsApp num lugar | Mais de 20 mil contadores, depoimentos | Demonstração gratuita | Sob medida, por número de CNPJs |
| **Acessórias** | Gestão de processos do escritório | Mais de 10 mil escritórios | Demonstração com consultor | Não mostra; atrai com calculadora de lucratividade por cliente e guias |
| **e-Auditoria** | Reforma e auditoria fiscal | Aulões, conteúdo | Contagem regressiva na home ("Faltam 34 dias para a decisão de setembro de 2026") e calculadora grátis "IBS e CBS dentro ou fora do DAS?" | Não mostra; o simulador completo (XML + PGDAS) é pago |
| **Basis** (EUA) | Agentes fazem o trabalho de ponta a ponta; o contador revisa e assina | 75% menos tempo classificando, 35% mais clientes por júnior, fechamento de 10 para 6 dias | Piloto começando por uma área | Sob consulta |
| **Rillet** (EUA) | Fechamento no dia zero | 93% dos lançamentos automáticos, 7 dias a menos por fechamento, 45 dias para implantar | Demonstração | Sob consulta |
| **Truewind** (EUA) | Só as exceções vão ao revisor | Casos com nome ("fechamento mensal em 45 minutos"), SOC 2 Tipo 2 | Demonstração | Sob consulta |
| **Digits** (EUA) | Contabilidade automática | Teste de 30 dias | Teste | **Por resultado**: o escritório só paga pelo cliente cuja contabilidade sai automatizada |
| **Numeric** (EUA) | Fechamento com IA | Muito conteúdo (guias, modelo de maturidade do fechamento) | Demonstração | Público |

## 2. O padrão e a brecha

- **No Brasil, as páginas são iguais:** plataforma completa, quantos escritórios usam, "fale com
  um consultor", preço escondido e uma isca (calculadora, planilha, aulão). Todas dizem "IA".
- **Nos EUA, a página vende resultado em número:** dias de fechamento, horas, clientes a mais
  por pessoa, sempre com "a IA propõe, o contador aprova".
- **A brecha:** ninguém no Brasil mostra a conta de cada número, publica a régua (e a regra de
  parada) do piloto ou cobra por resultado.
- **Cuidado:** a e-Auditoria já usa a decisão do DAS com contagem regressiva como isca. A Ledvia
  não pode ser só mais uma calculadora. O que ela tem de diferente: **a carteira inteira de uma
  vez**, comprador separado por CNPJ a partir dos dados que o escritório já tem, **uma faixa
  quando falta dado** (em vez de uma média) e a decisão dentro do fechamento do mês.

## 3. A proposta do piloto: veredito

A página em [`piloto/proposta.html`](piloto/proposta.html) é uma **proposta para um escritório**,
para deixar depois da conversa, e não a página pública da empresa. Como proposta, faz sentido e
já está acima da média em quatro pontos: régua com regra de parada, "o que a Ledvia não faz",
calendário real e risco zero (grátis, exporta e apaga).

Ficava abaixo dos grandes em cinco pontos, que foram ajustados:

| Antes | Agora |
|---|---|
| O topo vendia o processo ("30 dias fechando o mês") | O topo vende o resultado: mais fechamentos com a mesma equipe, medidos |
| Nenhum valor em R$ (contra o nosso próprio princípio) | Exemplo da decisão de março com as empresas fictícias da demo, com a conta de uma linha |
| O custo da IA era um critério do escritório | Saiu da régua: o custo é problema nosso e medimos à parte (segue na página Piloto) |
| Sem próximo passo | "Próximo passo: escolher a data do dia 0 e os clientes" |
| Março aparecia só numa nota | O piloto termina antes da janela abrir; a lista fica pronta para março |

**Fica para o fundador:** um bloco "quem faz" (nome, foto, trajetória), o contato oficial e o
preço depois do piloto.

## 4. A estratégia

### Posicionamento: fechamento com recibo

- **Não** "IA contábil": todo mundo diz isso, e 84% dos CFOs adotam IA mas só 7% veem impacto alto.
- **Sim:** "cada número com a conta ao lado". A IA explica, o código calcula e o contador aprova.
  Frase curta para a marca: **a conta aparece**.
- **Promessa:** mais fechamentos com a mesma equipe. No Brasil falta analista; vender capacidade
  (clientes a mais), não "economia de tempo".
- **Ao lado do Domínio, não contra:** a Ledvia não troca o sistema contábil; lê o que o cliente
  usa e exporta para o escritório. Já no produto: o mês revisado sai num arquivo que o Domínio
  importa (Importação Padrão, lançamentos em lote), sem redigitar.

### A oferta de entrada: diagnóstico da carteira

Grátis, a partir do que o escritório já tem (faturamento de 12 meses dos clientes do Simples,
por XML, planilha ou ERP):

1. a lista da decisão de março, cliente a cliente, com a conta e a faixa;
2. as oportunidades em R$ da carteira.

O escritório leva aos clientes e pode cobrar como consultoria. O diagnóstico vira o mês zero do
piloto, e quem pediu já mostrou dados: o lead mais qualificado possível.

**No produto:** a página Diagnóstico do cliente monta, para cada cliente, a decisão da janela e as
oportunidades em R$ com a conta, no nome do escritório. Imprime em A4, salva em PDF e copia em
texto. O rodapé leva uma linha pequena, "Contas feitas com a Ledvia: a conta aparece": cada
diagnóstico entregue mostra a marca a um cliente de escritório. Decidido: a linha fica, como canal
de aquisição (cada cliente de escritório que recebe o diagnóstico vê de onde vem a conta).

**Versão no navegador (o argumento de LGPD mais forte do mercado):** a conta roda no motor em
WebAssembly e os dados não saem do computador do contador. Pronta em `site/decisao-de-marco/`:
o contador solta os XML (NF-e, NFC-e, NFS-e, soltos ou em .zip), uma planilha ou digita os
totais, e vê a lista da carteira com a conta de cada cliente. O motor da página tem 142 KB com
gzip; 20 mil XML em um .zip são lidos e calculados em cerca de 1 segundo (4 núcleos, medido com
`scripts/site/testar-decisao.cjs`). A leitura foi conferida com 1.054 XML reais e públicos de 277
repositórios: 351 NF-e/NFC-e e 390 NFS-e (padrão nacional, ABRASF 1.0 e 2.x de vários provedores,
São Paulo e IPM) iguais a uma leitura de referência independente (`scripts/site/acervo-xml/`). Falta o domínio e o contato do fundador no botão final.

### Calendário: urgência que é real

| Quando | Gancho | Peça |
|---|---|---|
| Março de 2027 | Fechamento de fevereiro, o último mês de PIS/Cofins (adiado pelo STF em 21/12/2026; falta o Plenário) | Checklist da transição (já no produto: itens com o valor de cada um para Lucro Presumido e Real) e conteúdo curto |
| Fevereiro de 2027 | Diagnóstico para março | Página com contagem regressiva e aulão ao vivo |
| 1º a 31/03/2027 | Janela do Simples (IBS/CBS por fora de julho a dezembro) | "A lista da sua carteira está pronta" |
| Setembro de 2027 | Nova janela, para janeiro a junho de 2028 | O diagnóstico volta: **o gancho se repete a cada semestre** |

As datas da janela precisam da validação de um contador ou tributarista antes de entrar em
qualquer peça pública.

### Preço como argumento

- Piloto grátis; depois, **preço público por cliente fechado**: o escritório só paga pelo cliente
  cujo fechamento saiu pela Ledvia no mês. A Digits já cobra por resultado nos EUA; no Brasil
  ninguém faz.
- É viável porque o agente de fechamento não chama IA: o custo por cliente é quase zero.
- O valor sai das horas medidas no piloto (fórmula em [`piloto/acompanhamento.md`](piloto/acompanhamento.md)).
  A página Piloto já faz a conta: valor do tempo poupado por cliente fechado, teto (o menor entre
  o valor conservador e o adicional das plataformas), o que fica com o escritório e o extrato dos
  clientes fechados no mês. Falta só o número público, que é decisão do fundador.

### Prova sem clientes, e sem inventar

1. Demonstração sem cadastro (já existe).
2. As regras de cálculo publicadas para qualquer contador auditar (de
   [`piloto/regras-para-validar.md`](piloto/regras-para-validar.md)).
3. A régua do piloto pública, com a regra de parada.
4. Depois dos pilotos: casos com os números da página Piloto (minutos antes e depois, do CSV),
   com o nome do escritório só com autorização por escrito.
5. Revisão das regras por um contador ou tributarista com nome, quando houver.

Nunca: depoimento inventado, logo de cliente sem contrato, "líder", número de escritórios que
não temos, contagem regressiva falsa.

### Canal

1. **O fundador vende os 10 primeiros:** lista de 50 escritórios do perfil, diagnóstico como
   abertura, [`piloto/roteiro-conversa.md`](piloto/roteiro-conversa.md) na reunião.
2. **Aulão ao vivo** "a decisão de março com os dados da sua carteira", com um contador que já
   produz conteúdo.
3. **Comunidades:** Sescon, eventos do CRC, grupos de contadores no WhatsApp.
4. **Indicação**, depois dos primeiros pagantes (meses grátis para quem indica).

### Funil e metas (hipóteses para medir toda semana)

| Etapa | Meta até 31/03/2027 |
|---|---|
| Diagnósticos pedidos | 30 |
| Diagnósticos entregues | 20 |
| Conversas | 10 |
| Pilotos | 3 |

## 5. A página pública, quando montar

1. **Topo:** promessa em resultado, a frase do mecanismo, "Diagnóstico grátis da carteira" e
   "Ver a demo sem cadastro", imagem do produto com "Ver a conta" aberto e a contagem regressiva
   até a janela, calculada.
2. **Funciona com o que você usa:** Domínio, Omie, Conta Azul, Bling, OFX, planilha, XML (em
   texto, sem logos de terceiros).
3. **Três resultados:** tempo, dinheiro, confiança, cada um com um número da demo (fictício e
   rotulado) até haver número de piloto.
4. **Por que não é mais uma IA:** no APEX-Accounting o melhor modelo atende 56% dos critérios;
   por isso o código calcula, a IA explica e o contador aprova.
5. **A decisão de março** com a calculadora no navegador.
6. **O piloto**, com a régua e a regra de parada.
7. **Preço** público.
8. **Segurança e LGPD:** só o que é verdade hoje (sem SOC 2).
9. **Quem faz:** o fundador, com foto.
10. **Perguntas:** substitui o Domínio? A IA erra? Quem assina? Onde ficam os dados?
11. **Chamada final.**

Página estática, sem rastreadores pesados, abrindo em menos de 1 segundo. O domínio é o único
custo.

## 6. Próximos passos no produto

1. ~~Expor a decisão da reforma no WASM e ler XML de NF-e no navegador (calculadora pública).~~
   Feito: `site/decisao-de-marco/` (montar com `scripts/site/montar-decisao.sh`).
2. ~~Na página Piloto, converter os minutos poupados em **fechamentos a mais por mês com a mesma
   equipe**, calculado em código.~~ Feito: bloco no topo da página Piloto, com a conta, o
   cenário conservador (p75) e os honorários que cabem (`backend/src/piloto.rs`, `capacidade`).
3. ~~Exportar o diagnóstico da carteira (decisão de março + oportunidades) em uma página para o
   escritório levar ao cliente.~~ Feito: página **Diagnóstico do cliente** (uma por cliente, com a
   conta de cada valor; imprime em A4, salva em PDF e copia em texto para e-mail ou mensagem).

## Fontes

- Basis: [início](https://www.getbasis.ai/), [escritórios](https://www.getbasis.ai/accounting-firms),
  [pequenos escritórios](https://www.getbasis.ai/solutions/small-firms),
  [CAS](https://www.getbasis.ai/product/cas-advisory)
- Rillet: [fechamento](https://info.rillet.com/automate-month-end-close-fastest-path),
  [razão contínuo](https://www.rillet.com/product/automated-general-ledger)
- Truewind: [início](https://truewind.ai/), [escritórios](https://truewind.ai/solutions/cas-firms)
- Digits: [preço para escritórios](https://digits.com/accountants/pricing),
  [preço por resultado](https://www.cpapracticeadvisor.com/2026/04/07/digits-announces-outcome-based-pricing-for-accounting-firms/181110/)
- Numeric: [preço](https://www.numeric.io/pricing),
  [modelo de maturidade](https://www.numeric.io/blog/month-end-close-maturity-model)
- Domínio: [início](https://www.dominiosistemas.com.br/),
  [Domínio One](https://www.dominiosistemas.com.br/solucoes/dominio-one/)
- Conta Azul: [contadores](https://contaazul.com/contadores/), [parceria](https://contaazul.com/parceiros/)
- Nibo: [contador](https://www.nibo.com.br/contador)
- Acessórias: [início](https://acessorias.com/site/),
  [calculadora de lucratividade](https://conteudos.acessorias.com/material-calculadora-de-lucratividade-oficial)
- e-Auditoria: [início](https://e-auditoria.com.br/),
  [calculadora dentro ou fora do DAS](https://www.e-auditoria.com.br/blog/recursos/mr-ibs-cbs-dentro-ou-fora-do-das/),
  [simulador](https://www.e-auditoria.com.br/solucoes/para-reforma-tributaria/simulador-da-reforma-tributaria/)
