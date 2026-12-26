# Pesquisa de mercado e velocidade — dezembro de 2026

Objetivo: decidir o que construir sem virar commodity. Primeira versão em 20/12/2026; a
seção 0 é a atualização de 25/12 (o design está na seção 6), depois dos 4 blocos do MVP (base contábil, checklist,
papéis de trabalho e agente de fechamento). Fontes no fim. Números de empresas vêm de
imprensa e do próprio fornecedor: são indícios, não auditoria.

## 0. Atualização de 25/12/2026

### O que mudou

| Fato | Por que importa para a Ledvia |
|---|---|
| **Agente de fechamento virou item de plataforma.** A Anthropic publicou um modelo pronto de "Month-End Closer" (checklist, lançamentos, conciliações, relatório), em código aberto, entre 10 agentes de finanças (mai/2026). O Intuit tem o **Agentic Books Close**, grátis no beta até 20/01/2027 e depois um adicional pago por cliente. | "Um agente que fecha o mês" sozinho não diferencia: qualquer escritório monta um com o modelo da Anthropic, e o dono do sistema contábil entrega dentro da ferramenta. O que sobra é **número certo, com recibo, sobre os dados brasileiros bagunçados**. |
| **A IA ainda não fecha o mês sem supervisão.** No APEX-Accounting da Mercor (com a Ramp), o melhor modelo atende 56% dos critérios e 58% das tarefas nunca são resolvidas por inteiro. Em tarefas curtas e bem definidas, os modelos já superam contadores juniores. | Confirma a nossa arquitetura: o código calcula e propõe, a IA explica, o contador aprova e pode desfazer. É também o argumento de venda: "o agente não inventa lançamento; cada um tem a conta ao lado". |
| **Adoção alta, resultado baixo.** Em pesquisa com 183 CFOs, 84% adotam ou planejam adotar IA, mas só 7% relatam impacto alto; 65% apontam o fechamento como o maior gargalo. | Vender resultado medido (horas, dias de fechamento, R$ encontrados), não "IA". O Piloto já mede isso em código. |
| **No Brasil:** o Domínio IA (Thomson Reuters) saiu em out/2026, dentro do sistema da maioria dos escritórios. A **Norma** (IA para gestão tributária, CBS/IBS) captou US$ 2 mi em dez/2026 e diz atender mais de 5 mil escritórios. | A dor tributária da reforma tem dono emergente. Nosso ângulo é outro: o fechamento e o número do cliente, com a reforma como consequência calculada, não como produto separado. |
| **Reforma, o calendário real:** o Senado fixou a referência da CBS em 10,5% (Resolução 61/2026, 9/12/2026; 10,4% em 2027 com o redutor). Em 21/12/2026 o STF homologou acordo que adia a cobrança da CBS e das novas alíquotas do IBS para 1º/03/2027 ([Sovos](https://sovos.com/pt-br/blog/tributos/stf-adia-reforma-tributaria-cbs-ibs-marco-2027)): **fevereiro de 2027 é o último mês de PIS e Cofins**, se o Plenário confirmar (sem data). Depois disso, as retenções de PIS/Cofins (4,65%) devem sumir e a CSLL de 1% fica; falta confirmar como a retenção acompanha o adiamento. O split payment começa opcional e só entre empresas. | O simulador da Ledvia já usa 10,4% por padrão (bate com a resolução). O fechamento de fev/2027 é um fechamento de transição: créditos acumulados de PIS/Cofins, retenções que mudam. |
| **Simples: a janela de setembro/outubro de 2026 fechou.** A próxima é **de 1º a 31 de março de 2027**, para recolher IBS/CBS por fora do DAS de julho a dezembro de 2027. | A decisão por cliente volta em 3 meses. É a oportunidade comercial mais datada que temos, e o motor já faz a conta. |

### Onde a Ledvia está

| O que o mercado oferece | Quem | A Ledvia hoje |
|---|---|---|
| Base contábil a partir de dados soltos | Rillet, Digits (substituem o ERP) | Partidas dobradas a partir de ERP, planilha e OFX, sem trocar o sistema do cliente; contas do extrato unidas às do ERP por regra |
| Checklist e gestão do fechamento | Numeric, FloQast, Intuit Books Close | Checklist com conferências automáticas e prazos |
| Papéis de trabalho para revisão | Basis, Truewind | Conciliação de cada conta patrimonial, com suporte e diferença explicada |
| Agente que propõe lançamentos de ajuste | Basis, modelo da Anthropic, Intuit | Agente **em código, sem chamada de IA**: custo zero por cliente, mesmo resultado sempre, cada valor com o cálculo, aprovação e desfazer |
| Consultoria em R$ | Fathom, Jirav | Oportunidades da carteira, reforma, caixa de 13 semanas, benchmark por CNAE |

**Diferenciais que se sustentam:** números com recibo (a IA não faz conta); dados brasileiros
(OFX, planilha bagunçada, Simples, reforma); preço possível porque o agente não gasta IA;
servidor MCP (o escritório usa os números da Ledvia no próprio assistente).

**Riscos:** o Domínio e a Conta Azul colocarem fechamento automático dentro do sistema que o
escritório já paga; um escritório grande montar o próprio agente com o modelo da Anthropic. A
resposta é a mesma: chegar primeiro aos escritórios pequenos e médios com resultado medido e
regras conferidas por contador.

### Ordem proposta agora

1. **Piloto com um escritório real.** Os 4 blocos estão prontos; faltam dados reais e um
   contador validando as regras marcadas no código (provisão pela mediana de 3 meses,
   palavras do extrato → categoria, transferências, pontuação de conciliação, fatias do DAS).
2. **Decisão de março de 2027 na carteira:** em Oportunidades, os clientes do Simples com
   vendas relevantes a empresas, a diferença em R$ entre ficar no DAS e recolher por fora, e o
   prazo de 31/03. O motor já calcula por cliente; falta juntar na carteira.
3. ~~**Fechamento de dezembro de 2026 como transição:** item no checklist para Lucro Presumido
   e Real (último mês de PIS/Cofins, créditos acumulados, retenções de 2027).~~ Feito: o checklist
   de dezembro ganha os itens da transição com o valor de cada um (`motor/src/transicao.rs`).
4. ~~**Preço por cliente fechado**, abaixo do adicional por cliente das plataformas e com o
   Piloto mostrando as horas poupadas. A Digits já cobra por resultado.~~ Feito na página Piloto:
   valor por cliente fechado, teto, sobra do escritório e extrato dos clientes fechados. O número
   público continua decisão do fundador.
5. ~~Depois: integração com o Domínio e outros sistemas contábeis (exportar os lançamentos
   aprovados), para a Ledvia somar ao sistema do escritório em vez de competir com ele.~~ Feito
   para o Domínio: com o fechamento revisado, o mês sai no leiaute de lote do Domínio, com de-para
   das contas e aviso de mês já exportado (`motor/src/dominio.rs`). O leiaute veio de três
   implementações abertas que o usam; confere-se na primeira importação real. Próximos: SCI e
   Alterdata, quando um escritório do piloto usar.

### Situação do plano de 20/12

Tudo o que a seção 5 pedia foi feito: oportunidades em R$, simulador da reforma com a
legislação citada, respostas instantâneas pelo código, demo com "encontramos R$ X", por que
mudou, memória do escritório, caixa de 13 semanas, servidor MCP, pedidos pelo WhatsApp (link
de resposta, sem a API paga da Meta) e benchmark por CNAE.

## 1. Para onde o dinheiro está indo

| Tipo | Exemplos | O que fazem |
|---|---|---|
| Agentes para escritórios | **Basis** (US$ 100 mi, avaliação de US$ 1,15 bi, fev/2026), **Truewind** (YC W23) | Agentes de longa duração fazem conciliação, lançamentos e papéis de trabalho; o contador revisa. A Basis diz atender cerca de 7 das 25 maiores firmas dos EUA. |
| Fechamento e razão nativos de IA | **Rillet** (US$ 100 mi, US$ 1 bi, ago/2026), **Numeric** (US$ 51 mi, nov/2025), **Campfire** (YC S23) | Substituem o ERP/fechamento de empresas médias. |
| Escritório de contabilidade nativo de IA | **Rational** e **Last Accounting Company** (YC S2026), **Balance** (YC W26), **Accrual** (US$ 75 mi), **BOND** no Brasil (R$ 10 mi) | Vendem o serviço contábil inteiro, com IA por baixo e contador assinando. |
| Compra de escritórios (roll-up) | **Crete** (US$ 500 mi, apoiada pela Thrive), **Numica** | Compram carteiras e automatizam. A BOND também avalia comprar carteiras no Brasil. |
| Contas a pagar / a receber | Clerked, Fazeshift, FullSeam, Mod AI (YC) | Uma rotina só, de ponta a ponta. |

**No Brasil, os grandes já entraram:** a Thomson Reuters lançou o **Domínio IA** (out/2026)
dentro do sistema que a maioria dos escritórios usa; a **Conta Azul IA** lê documentos que
chegam por WhatsApp, e-mail e DDA, e a Conta Azul comprou a Mister Contador (jul/2026).

### O que isso diz sobre commodity

- **Vira commodity rápido:** chat com os dados, leitura de documentos, classificação de
  lançamentos, painel com DRE. Os donos do ERP e do sistema contábil vão entregar isso de
  graça, dentro da ferramenta que o escritório já usa.
- **Não vira commodity (ainda):** o que exige julgamento com responsabilidade técnica e
  números que o contador assina. É aí que a Basis cresce: ela entrega **papéis de trabalho
  para revisão**, não respostas de chat.
- **Modelo de preço novo:** a Digits passou a cobrar por cliente **só quando a maior parte
  das transações é automatizada** (abr/2026). Preço por resultado é um diferencial de
  venda que combina com o nosso Piloto, que já mede resultado em código.

## 2. O que o escritório brasileiro precisa agora

**A reforma tributária é a maior dor do mercado e a maior janela:**

- 58% dos contadores não se sentem preparados; 82% acham que a demanda vai subir (IOB, 347
  contadores, 2025).
- 61% dos escritórios ainda não mapearam o impacto da reforma nos clientes (Fenacon).
- De 2026 a 2033 o escritório opera **dois sistemas tributários ao mesmo tempo**.
- A escolha do **regime híbrido do Simples** (IBS/CBS dentro do DAS ou por fora, para dar
  crédito ao comprador empresa) é citada como o novo serviço de consultoria. Cada cliente do
  Simples precisa dessa conta, e quase ninguém tem ferramenta que a faça com os dados reais.

**Consultoria é onde está a margem:** 96% das firmas nos EUA já oferecem consultoria
(Wolters Kluwer, 2026), e 70% dizem que a IA superou a expectativa nessa área. Só 11% têm
a tecnologia integrada; a integração é o ponto fraco.

**WhatsApp é o canal real:** cerca de 80% das mensagens entre contador e cliente são
repetitivas (dado de fornecedor, ler com cautela); o risco operacional cresce com a carteira.

## 3. Os cinco temas que estavam fora: o que fazer com cada um

A regra continua: a IA explica e sugere, o código calcula. Cada tema abaixo foi pensado para
**reforçar** essa regra, não para contorná-la.

| Tema | O mercado | Nossa versão (não commodity) | Quando |
|---|---|---|---|
| **Reforma tributária** (simulador) | Todos falam, poucos calculam com o dado do cliente | Motor compara, por cliente, ficar no DAS × recolher IBS/CBS por fora, com a conta passo a passo e o efeito no preço para clientes empresas | **Agora** (com as alíquotas conferidas por especialista) |
| **RAG** (busca em documentos) | Domínio IA usa conhecimento tributário embutido | Base de **legislação citada** (LC 123, LC 214, normas do IBS/CBS): a IA cita o artigo; a conta continua no motor. Também busca na memória do escritório (correções passadas) | Junto com a reforma |
| **MCP** | Intuit (QuickBooks) e Xero já publicam servidores MCP | **Ledvia como servidor MCP**: o contador usa o Claude ou outro assistente e recebe os números da Ledvia **com recibo**. Viramos a fonte confiável dos números, em vez de mais uma tela | Depois da demo (custo baixo: as ferramentas já existem) |
| **Preditivo** | Jirav e Fathom fazem projeção e cenários | **Caixa das próximas 13 semanas** em código, com os títulos a receber e a pagar: "vai faltar R$ X na semana de 12/fev". Já temos projeção com sazonalidade; falta o curto prazo | Depois da reforma |
| **Benchmark** | Fathom compara carteiras inteiras | Comparar com **clientes do mesmo CNAE dentro do escritório** (dado que o escritório já tem e ninguém mais vê). Entre escritórios só com volume e consentimento | Feito: carteira + rede opcional com reciprocidade e grupo mínimo de 5 (`motor::benchmark`) |
| **WhatsApp** | Conta Azul recebe documentos por WhatsApp | O canal dos **pedidos ao cliente** que já existem: o cliente responde a pendência pelo WhatsApp e a resposta entra conferida. Exige conta na API oficial do WhatsApp (Meta), com custo por conversa | Depois do piloto, com o primeiro escritório |

## 4. Velocidade: diagnóstico e o que já foi corrigido

Medido em 20/12/2026, servidor em modo de produção, base da demo.

**Servidor:** todas as rotas medidas respondem em **1 a 9 ms** (painel, FP&A, ponte,
carteira, fila, fechamento por regras). O gargalo não era o servidor.

**Navegador (corrigido nesta rodada):**

| Problema | Antes | Depois |
|---|---|---|
| Arquivo principal sem compressão | 647 KB a cada abertura | 105 KB comprimido (br/gzip) |
| Sem cache nos arquivos | baixava tudo de novo | guardado por 1 ano (o nome muda a cada versão) |
| Todas as páginas num arquivo só | 647 KB de uma vez | cada página separada, baixada em segundo plano |
| Biblioteca do QR code (2FA) sempre carregada | sempre | só ao configurar o 2FA |
| Saúde pedida duas vezes; login, saúde e clientes em fila | 3 idas à rede em sequência | saúde e usuário em paralelo, uma chamada só |
| Título da página aparecendo | 330 a 480 ms | **50 a 180 ms** |

**IA (o que ainda pesa):**

| Ponto | Situação | Próximo passo |
|---|---|---|
| Histórico reenviado a cada passo de ferramenta | **Corrigido:** cache do histórico ligado no assistente | Medir com chamadas reais (o Registro da IA já mostra tempo e tokens de cache) |
| A resposta aparece toda no fim | Os passos aparecem ao vivo, o texto só no final | Mostrar o texto enquanto é escrito, com o selo "conferindo números"; se o verificador reprovar, a versão corrigida substitui |
| Toda pergunta usa o mesmo esforço | `medium` para tudo | Perguntas diretas ("qual a receita de outubro?") respondidas **pelo código, sem IA**, na hora; IA só para o que precisa de raciocínio |
| Correção do verificador custa uma volta inteira | Necessária para a regra "IA não faz conta" | Manter; medir quantas vezes acontece |

Os tempos reais da IA só podem ser medidos com chamadas pagas. Não foram feitas: dependem
da sua aprovação.

## 5. Ordem proposta (20/12, já cumprida: ver seção 0)

1. **Oportunidades da carteira em R$** (regime, fator R, recebíveis): o escritório vê
   receita nova, não só horas poupadas.
2. **Simulador da reforma** por cliente, com a legislação citada (RAG).
3. **Respostas instantâneas pelo código** e o texto da IA aparecendo enquanto é escrito.
4. **Demo** abrindo com "encontramos R$ X na sua carteira".
5. Depois: por que mudou (causa em código), memória do escritório, caixa de 13 semanas,
   MCP, WhatsApp e benchmark interno.

## 6. O design da demo faz sentido? (26/12/2026)

**Resposta: a ideia central sim; a navegação e a hierarquia dos botões precisavam de ajuste.**

**Limite desta pesquisa.** Os sites dos concorrentes estavam fora da rede liberada, então as telas
deles **não foram vistas**. O que segue vem de resultados de busca (textos de fornecedores,
avaliações e sistemas de design) e da observação das nossas telas. Não houve teste com contador:
a prova final é o piloto.

### O que a pesquisa sustenta (manter)

| Escolha nossa | Indício no mercado |
|---|---|
| Cada valor com "Ver a conta" | Pedido recorrente de contadores: a Sage diz que eles não confiam em IA "caixa-preta"; a Basis vende "todo número volta à fonte" |
| A IA prepara, o contador aprova | A Caseware/IDC (mais de 1.000 profissionais) aponta a exigência de julgamento humano; a Basis trabalha igual |
| Fechamento com checklist e variação explicada | É o mais elogiado do Numeric no G2: uma lista só e análise de variação com texto editável |
| Abrir em "Encontramos R$ X" | Auditor Simples e Revisco também partem do valor a recuperar e do período. **O valor sozinho não é exclusivo nosso**; a diferença é ele estar dentro do fechamento, com a conta aberta |

### O que não fazia sentido (ajustado)

| Problema observado | Ajuste |
|---|---|
| 23 telas em uma lista única, com as etapas do fechamento misturadas às demais | Menu em cinco seções com título, na ordem do trabalho. Os itens continuam visíveis, sem submenu |
| Até quatro botões do mesmo peso por oportunidade | "Ver a conta" e "Mensagem para o cliente" viraram links; só a decisão (descartar ou levar ao cliente) fica como botão |

### O que ainda vale fazer

1. **Observar um contador usando**: achar um valor, conferir a conta e revisar um fechamento, sem ajuda.
2. **Medir quais telas o piloto abre** antes de juntar ou esconder alguma. O menu ainda rola em
   telas de 900 px de altura.
3. **Selic na restituição do DAS**: o valor mostrado é o principal, sem a correção.
4. **Demo curta para visitante**: os levantamentos divergem sobre o tamanho ideal (Navattic fala em
   1 a 6 passos; a Arcade, em 12) e são de quem vende a ferramenta. Poucas telas primeiro, o resto a um toque.

## Fontes

- [Anthropic: agentes para serviços financeiros](https://www.anthropic.com/news/finance-agents) · [The Register](https://www.theregister.com/2026/05/05/anthropic_unleashes_finance_agents_claude/) · [modelos de fechamento](https://dev.to/raxxostudios/claude-just-shipped-finance-agent-templates-pitches-valuations-and-month-end-close-3j0c)
- [Intuit Accountant Suite: Books Close e beta até jan/2027](https://quickbooks.intuit.com/hk/accountants/intuit-accountant-suite/) · [Intuit Connect 2026](https://www.cpapracticeadvisor.com/2026-11-03/intuit-connect-2026-ai-agents-a-new-partner-program-and-a-unified-platform-take-center-stage/193101) · [Accounting Today](https://www.accountingtoday.com/news/intuit-plans-bigger-ai-rollout-with-accountants)
- [Mercor: APEX-Accounting](https://mercor.com/blog/introducing-the-ai-productivity-index-for-accounting/) · [leaderboard](https://www.mercor.com/apex/apex-accounting-leaderboard/) · [The Decoder: ainda não fecha sem supervisão](https://the-decoder.com/ai-beats-licensed-accountants-on-speed-and-accuracy-but-still-cant-close-the-books-without-supervision/) · [humanos × modelos](https://www.mercor.com/blog/human-baselines-for-benchmarks-ai-now-outperforms-junior-accountants/)
- [Rodadas de IA contábil (out/2026)](https://newmarketpitch.com/blogs/news/ai-accounting-funding-news) · [mapa do mercado](https://www.agentlink.finance/research/ai-tools-for-cpa-firms)
- [Fechamento expõe gargalos de IA no caixa (183 CFOs)](https://jornaldebarueri.com.br/tecnologia/fechamento-expoe-gargalos-de-ia-no-caixa) · [IA no fechamento dos escritórios](https://jornalcontabil.com.br/noticia/inteligencia-artificial-e-habilidades-programadas-prometem-ampliar-produtividade-dos-analistas-contabeis/)
- [Norma capta US$ 2 mi](https://startups.com.br/negocios/norma-de-ia-para-gestao-tributaria-capta-us-2m/) · [IA automatiza tarefas contábeis (Domínio IA)](https://www.contabeis.com.br/noticias/80116/ia-automatiza-tarefas-e-apoia-analise-contabil/)
- [CBS em 2027: alíquota e split payment](https://www.contabeis.com.br/artigos/81743/cbs-em-2027-aliquota-rad-e-split-payment/) · [CBS 2027 e fim do PIS/Cofins](https://mvconsultores.com.br/cbs-2027/) · [retenções em 2027](https://www.adhoccontabil.com.br/central-artigo.php?slug=retencoes-2027-pis-cofins-csll-irrf-inss) · [STF mantém o cronograma](https://www.contabeis.com.br/noticias/81939/stf-mantem-cronograma-da-cbs-e-do-ibs-para-2027/)
- [Receita Federal: prazos do Simples 2027](https://www.gov.br/receitafederal/pt-br/assuntos/noticias/2026/setembro/simples-nacional-2027-entenda-os-novos-prazos-e-faca-sua-escolha-com-consciencia-e-tranquilidade) · [Portal do Simples: opção pelo regime regular](https://www8.receita.fazenda.gov.br/simplesnacional/noticias/NoticiaCompleta.aspx?id=c739e03c-8482-473f-8e82-f38ec3b13637) · [Simples e MEI em 2027](https://www.contabeis.com.br/noticias/81660/simples-nacional-e-mei-em-2027-o-que-muda-com-a-reforma-tributaria/) · [Radar da Reforma](https://radardareformatributaria.com/simples-nacional-2027-ibs-cbs-reforma-tributaria/)
- [Y Combinator: empresas de finanças e contabilidade](https://www.ycombinator.com/companies/industry/Finance) e [Truewind](https://www.ycombinator.com/companies/truewind)
- [Balance (YC W26)](https://www.founderland.ai/articles/balance-launches-ai-accounting-platform-for-smbs-with-yc-bac-mm6fyc0c) · [FullSeam (YC W26)](https://www.ycombinator.com/launches/PT2-fullseam-your-ai-powered-finance-and-accounting-teammate) · [lista de empresas YC do setor](https://www.vcbacked.co/yc/industry/finance-and-accounting)
- [Basis capta US$ 100 mi](https://www.cpapracticeadvisor.com/2026/02/24/basis-raises-100-million-to-deploy-ai-agents-for-accounting-firms/) · [SiliconANGLE sobre a Basis](https://siliconangle.com/2026/02/24/ai-accounting-startup-basis-secures-100m-1-15b-valuation-firms-adopt-agent-based-workflows/) · [como a Basis usa agentes](https://www.zenml.io/llmops-database/agentic-ai-for-automated-accounting-workflows-at-scale)
- [Rillet a US$ 1 bi](https://startupfortune.com/accounting-startup-rillet-hits-1-billion-valuation-as-ai-eats-cfo-busywork/) · [42 empresas de IA com US$ 1,23 bi em 2026](https://cpatrendlines.com/2026/10/24/the-42-ai-tech-firms-with-1-23-billion-in-new-2026-funding/) · [rastreador de rodadas](https://aiaccountingvendors.com/ai-accounting-startups)
- [Crete e o roll-up de US$ 500 mi](https://www.aol.com/news/thrive-backed-accounting-firm-crete-130200514.html) · [fundo para comprar escritórios pequenos](https://cpapracticeadvisor.com/2026/11/06/private-equity-group-raises-21-5m-to-acquire-small-accounting-firms/193246)
- [Accrual capta US$ 75 mi](https://www.letsmoney.com.br/rodadas-e-ma/accrual-capta-75mi/) · [BOND no Brazil Journal](https://braziljournal.com/o-nome-da-startup-e-bond-ai-bond-para-pmes/)
- [Domínio IA (Thomson Reuters)](https://sitecontabil.com.br/noticias_empresariais/ler/inteligencia-artificial-automatiza-rotinas-e-amplia-atuacao-consultiva-de-contadores) · [Conta Azul IA](https://contaazul.com/blog/conta-azul-ia/) · [Conta Azul compra a Mister Contador](https://contaazul.com/blog/conta-azul-adquire-mister-contador-automacao-contabil/)
- [Reforma amplia o papel dos escritórios](https://jornalcontabil.com.br/noticia/reforma-tributaria-amplia-o-papel-dos-escritorios-contabeis-e-abrem-uma-nova-frente-de-receita-com-tecnologia/) · [IOB: escritórios e a reforma](https://noticias.iob.com.br/reforma-tributaria-escritorio-contabilidade/) · [2027 como marco](https://jornalcontabil.com.br/noticia/reforma-tributaria-no-mercado-contabil-porque-2027-sera-um-marco-para-o-setor/) · [protagonismo dos contadores](https://www.contabeis.com.br/noticias/76361/reforma-tributaria-eleva-protagonismo-dos-contadores-e-deve-impulsionar-demanda-no-setor/)
- [Wolters Kluwer: Future Ready Accountant 2026](https://www.cpapracticeadvisor.com/2026/11/18/wolters-kluwers-future-ready-accountant-report-redesigning-work-around-ai-is-the-next-competitive-advantage/) · [AICPA: gestão da mudança e IA](https://www.aicpa-cima.com/news/article/aicpa-survey-cites-change-management-for-technology-and-ai-as-top-long-term-issue-facing-accounting-firms)
- [Fathom, Jirav e Digits para consultoria](https://resources.rework.com/tools/ai-tools/best-ai-tools-for-virtual-cfo-services-2026) · [Jirav × Fathom](https://www.jirav.com/blog/jirav-vs-fathom-deep-fpa-vs-financial-reporting)
- [MCP do QuickBooks](https://numeric.io/blog/quickbooks-mcp) · [servidores MCP de contabilidade](https://chatforest.com/reviews/accounting-bookkeeping-mcp-servers/) · [Xero MCP](https://mcpservers.org/tr/servers/XeroAPI/xero-mcp-server)
- [Agentes de IA no atendimento de escritórios](https://www.contabeis.com.br/noticias/77278/como-escritorios-contabeis-podem-usar-agentes-de-ia-para-melhorar-o-atendimento-ao-cliente/) · [WhatsApp como risco operacional](https://contadores.cnt.br/projetos/54/noticias/tecnicas/2026/05/06/whatsapp-nos-escritorios-contabeis-solucao-improvisada-ou-risco-operacional.html)
- Design (seção 6): [Sage: contadores e a IA "caixa-preta"](https://www.accountingweb.co.uk/tech/accounting-software/sage-ceo-accountants-wont-trust-black-box-ai) · [Caseware/IDC](https://caseware.com/news/new-research-shows-two-thirds-of-audit-and-accounting-professionals-actively-embrace-ai-but-insist-on-human-judgment-and-accountability) · [Basis para escritórios](https://www.getbasis.ai/accounting-firms) · [Numeric no G2](https://www.g2.com/products/numeric/reviews?qs=pros-and-cons) · [Auditor Simples](https://auditorsimples.com.br/recuperacao-tributaria-do-simples-nacional-monofasicos/) · [Revisco](https://revisco.com.br/) · [NN/g: menu vertical](https://www.nngroup.com/articles/vertical-nav/) · [Visa: seções com título](https://design.visa.com/components/vertical-navigation/usage/) · [Navattic](https://navattic.com/report/state-of-the-interactive-product-demo-2026) · [Arcade](https://www.arcade.software/post/interactive-demo-benchmarks)
