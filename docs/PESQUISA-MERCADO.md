# Pesquisa de mercado e velocidade — dezembro de 2026

Objetivo: decidir o que construir antes de testar a demo, sem virar commodity.
Fontes no fim. Números de empresas vêm de imprensa e do próprio fornecedor: são indícios,
não auditoria.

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

## 5. Ordem proposta

1. **Oportunidades da carteira em R$** (regime, fator R, recebíveis): o escritório vê
   receita nova, não só horas poupadas.
2. **Simulador da reforma** por cliente, com a legislação citada (RAG).
3. **Respostas instantâneas pelo código** e o texto da IA aparecendo enquanto é escrito.
4. **Demo** abrindo com "encontramos R$ X na sua carteira".
5. Depois: por que mudou (causa em código), memória do escritório, caixa de 13 semanas,
   MCP, WhatsApp e benchmark interno.

## Fontes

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
