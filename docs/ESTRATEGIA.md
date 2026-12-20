# Estratégia — Ledvia

## A tese em uma frase

**Um analista contábil de IA para cada cliente do escritório**: ele junta os dados do
cliente, venham de onde vierem, responde qualquer pergunta em português mostrando de onde
tirou cada número e entrega o fechamento do mês já explicado, pronto para o contador revisar
e enviar.

## Princípio: valor em reais, não mais um número

Painel, chat com os dados e leitura de documentos viram recurso gratuito dentro do ERP e
do sistema contábil (ver `PESQUISA-MERCADO.md`). Para não virar commodity:

> **Toda função nova termina num valor em reais que o cliente do escritório entende,
> calculado em código, com a conta à mostra.**

Mostrar um número é commodity; mostrar "isto vale R$ X para você, e aqui está a conta" é
valor. O primeiro passo são as **oportunidades da carteira** (fator R, despesas acima do
padrão, recebíveis vencidos), e o Piloto mede quanto disso o escritório levou ao cliente.

## Para quem

- **Cliente ideal (ICP):** escritórios de contabilidade de 3 a 50 pessoas, com 50 a 500
  empresas na carteira, a maioria PMEs no Simples Nacional ou no Lucro Presumido.
- **Dores que pagam a conta:**
  1. O fechamento mensal consome horas por cliente: exportar do ERP, colar na planilha,
     conferir, montar a DRE e escrever o e-mail.
  2. O empresário pergunta "por que meu lucro caiu?" ou "por que paguei tanto imposto?", e a
     resposta exige garimpar dados.
  3. Os dados estão espalhados: cada cliente usa um ERP, um banco e uma planilha diferente.
- **Comprador:** o sócio do escritório. **Usuário:** o analista contábil ou financeiro.

## O que significa "agêntico" aqui

A IA não é um chat colado no produto: é ela quem **opera** o produto. Mas os números nunca
saem da cabeça do modelo.

| Camada | Quem faz | Por quê |
|---|---|---|
| Números (DRE, caixa, vencidos, conciliação) | SQL e funções determinísticas | São auditáveis, reproduzíveis e não alucinam |
| Orquestração: o que consultar, em que ordem, o que cruzar | Agente (Claude com ferramentas) | Perguntas abertas não cabem num relatório fixo |
| Explicação, alertas, perguntas ao cliente | Agente | É aqui que se ganha tempo do contador |
| Aprovação e envio | Contador | A responsabilidade técnica é dele |

Ferramentas do agente na v0: `consultar_sql` (somente leitura e isolada por cliente),
`calcular_fechamento`, `verificar_qualidade` e `listar_fontes`. **Cada passo aparece na
tela**, com o SQL e as linhas usadas. É isso que transforma "a IA disse" em "a IA mostrou",
e é o que faz um contador confiar.

### Escada de autonomia

1. **v0 — reativo (agora):** perguntas e respostas; fechamento sob demanda.
2. **v1 — proativo:** todo dia 3, o agente roda o fechamento de todos os clientes, aponta
   anomalias e deixa os rascunhos prontos. O escritório abre o dia com uma fila de revisão,
   e não com uma pilha de trabalho.
3. **v2 — executa com aprovação:** pede documentos faltantes ao cliente (WhatsApp ou
   e-mail), sugere a classificação de lançamentos sem categoria, propõe conciliações. Tudo
   passa por um clique de aprovação.

## Dados como um todo

Omie, Conta Azul e Bling são **plugins**, não o produto. O produto é uma camada de dados que
aceita qualquer fonte:

- **Bruto:** o payload original de cada fonte, versionado por hash. Dá para auditar e
  **reprocessar sem chamar a fonte de novo**.
- **Padronizado:** um modelo contábil único (lançamentos, movimentos bancários, notas,
  categorias, contrapartes) com linhagem até o registro bruto.
- **Analítico:** views de DRE, fluxo de caixa e títulos em aberto. É o que a IA e o
  fechamento consomem.

Fontes da v0: planilha (CSV/XLSX), extrato OFX, XML de NF-e, Omie, Conta Azul e Bling. Um
plugin novo (Tiny, Granatum, open finance, SPED) só precisa implementar `extrair` e
`normalizar`, sem tocar em SQL.

**Por que começar pelos arquivos:** planilha, OFX e XML não dependem de credenciais, de
programa de parceiro nem da homologação de API de terceiros. Um escritório consegue testar
no primeiro dia. Os ERPs entram assim que forem validados com contas reais.

## Rápido e fácil: princípios da v0

- **Um comando para rodar:** o binário Rust serve a API e o front-end. O banco é SQLite
  (zero configuração); o Postgres entra quando houver mais de um escritório.
- **Demo em um clique:** 4 empresas fictícias (uma de engenharia no Simples, Anexo V, com folha baixa para o fator R aparecer) com 12 meses de dados e anomalias plantadas,
  ingeridas pelo pipeline real. Serve para vender, testar e treinar.
- **Nunca trava:** sem chave de IA, o fechamento sai em "modo regras" e o painel funciona.
  Com a chave, o agente aparece.
- **Valor em 5 minutos:** subir uma planilha ou um OFX, fazer uma pergunta e gerar o
  fechamento.

## Escopo

**Dentro da v0:** camada de dados em 3 camadas; 6 plugins; conciliação automática do extrato
com os lançamentos; agente com passos visíveis; fechamento com métricas determinísticas e
explicação da IA; painel; credenciais cifradas; isolamento por cliente na geração de SQL.

**Fora da v0 (de propósito):** login e multiusuário, multiescritório, Postgres,
agendamento, envio automático, contabilidade societária completa (balancete e partidas
dobradas), apuração fiscal, folha e estoque.

## Plano

| Quando | Entrega | Critério de sucesso |
|---|---|---|
| Semanas 1–2 | Piloto com 3 escritórios usando planilha, OFX e XML | Cada um fecha ≥ 10 clientes pelo produto |
| Semanas 3–4 | ERPs validados com contas reais (Omie, Conta Azul, Bling), Postgres, login | 1 escritório com ≥ 30 clientes sincronizando |
| Semanas 5–8 | Agente proativo agendado (fila de revisão do mês), envio por WhatsApp/e-mail, eval de 50 perguntas reais | ≥ 70% dos fechamentos enviados sem edição relevante |

## Métricas

- **Tempo de fechamento por cliente** (meta: de ~2 h para ~15 min de revisão).
- **Precisão do agente:** acerto num conjunto fixo de perguntas reais com respostas
  conferidas (eval). Medir a cada mudança de prompt ou modelo.
- **Fechamentos enviados sem edição** / gerados.
- **Ativação:** escritório com ≥ 10 clientes conectados na primeira semana.

## Modelo de negócio (hipótese a validar)

- Cobrança **por CNPJ ativo por mês**, que acompanha o valor percebido pelo escritório.
- **Custo de IA (estimativa):** com Claude Opus 5.5 (US$ 4 por milhão de tokens de entrada
  e US$ 20 por milhão de saída), um fechamento de ~8 mil tokens de entrada e ~2 mil de
  saída custa cerca de **US$ 0,07**. Uma pergunta com 3 ou 4 chamadas de ferramenta, com o
  prompt de sistema em cache, fica em torno de **US$ 0,10 a 0,30**. É uma margem
  confortável mesmo com dezenas de perguntas por cliente por mês. Recalcular com o uso real.

## Riscos e mitigação

| Risco | Mitigação |
|---|---|
| A IA inventar números | Números só saem de ferramentas; SQL e linhas aparecem na tela; eval contínuo |
| Vazamento de dados entre clientes | Reescrita do SQL que força o filtro `cliente_id`, conexão somente leitura, whitelist de tabelas |
| LGPD e dados financeiros de terceiros | Credenciais cifradas, contrato de operador com o escritório, política de retenção, API da Anthropic (não treina com dados de API por padrão) |
| APIs de ERP (acesso, limites, mudanças) | Começar por arquivos; programas de parceiro; camada bruta permite reprocessar quando o mapeamento muda |
| Dados ruins na origem | Verificação de qualidade no fechamento (sem categoria, duplicidades, não conciliados) e pendências listadas para o cliente |
| Dependência do fornecedor de IA | Camada de IA isolada no back-end; métricas determinísticas funcionam sem IA |

## Decisões técnicas

- **Rust no servidor:** um único binário, rápido, barato de hospedar e seguro para lidar
  com credenciais e dados financeiros.
- **Loop do agente no próprio back-end (Messages API com ferramentas):** as ferramentas
  consultam a base local e o passo a passo é transmitido ao vivo (SSE). É o caminho mais
  simples e de menor latência para a v0. Para o agente proativo da v1, que roda fechamentos
  agendados, avaliar o Claude Managed Agents (implantações agendadas e sandbox hospedado
  pela Anthropic), comparando com um agendador próprio.
- **Modelo:** Claude Opus 5.5 por padrão (configurável em `MODELO_IA`), com fallback
  automático no servidor em caso de recusa e cache do prompt de sistema.
