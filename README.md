# Ledvia — v1

Analista contábil de IA para escritórios de contabilidade: junta os dados de cada cliente
(**qualquer fonte**: ERPs, planilhas, extrato bancário, XML de NF-e), organiza numa base SQL
em camadas, responde perguntas em português com um **agente** que consulta os dados (cada
passo visível, com o SQL usado), gera o **fechamento mensal explicado** de cada cliente e a
**leitura de FP&A** (orçado × realizado, projeção, indicadores e achados).

Como funciona, em PDF: [`docs/Ledvia-como-funciona.pdf`](docs/Ledvia-como-funciona.pdf)

Estratégia de produto: [`docs/ESTRATEGIA.md`](docs/ESTRATEGIA.md) · Pesquisa de mercado e velocidade: [`docs/PESQUISA-MERCADO.md`](docs/PESQUISA-MERCADO.md) · Estratégia comercial e página pública: [`docs/ESTRATEGIA-COMERCIAL.md`](docs/ESTRATEGIA-COMERCIAL.md) · Contrato da API: [`docs/contrato-api.md`](docs/contrato-api.md) · Marca e design system: [`docs/MARCA.md`](docs/MARCA.md)

## A regra mais importante: a IA não faz contas

Todo número que a Ledvia mostra vem do **código**: SQL e Rust, com fórmulas fixas e
testadas. A IA **explica e sugere**; ela não soma, não divide, não projeta.

| Garantia | Onde |
|---|---|
| Métricas, DRE, caixa, FP&A, projeção e sinais da carteira são calculados no motor | `dados/src/metricas.rs`, `fpa.rs`, `carteira.rs` |
| Conta nova que a IA precise (soma, variação, participação) vai para a **calculadora do motor**, nunca para a cabeça do modelo | ferramenta `calcular` → `dados/src/calculadora.rs` |
| Cada texto da IA é **conferido** com seis regras antes de aparecer; o que quebra volta uma vez e, se repetir, não é mostrado (chat) ou dá lugar ao texto do motor (fechamento) | `motor/src/regras_ia.rs` e `motor/src/verificador.rs` |
| Catálogo público de todas as fórmulas, com o arquivo e a função exata | tela **Como calculamos** e `GET /api/formulas` (`dados/src/formulas.rs`; um teste garante que cada função citada existe) |
| Avaliação contínua: 10 meses × 4 empresas, 100% dos números conferidos | `backend/tests/avaliacoes.rs` (roda no `cargo test`) |
| Leitura de planilhas medida contra gabarito (12 formatos bagunçados, ao centavo e mês a mês) | `avaliacao/` e `backend/tests/avaliacao_leitura.rs` (roda no `cargo test`) |
| A leitura da IA é **conferida pelo motor**: sinal de erro (tabela vazia, data ou valor não lidos) volta para a IA corrigir; na dúvida ela **pergunta** ao contador, e a resposta vira leitura confirmada | `motor::planilha::diagnosticar` e `ajustar`, `backend/src/importar.rs` (`autocorrigir`, `rota_responder`) |
| A IA **propõe** ações (mover conta, pedir ao cliente, tirar duplicado, gerar fechamento); só o contador aprova e o código executa | `backend/src/acoes.rs`, página **Agentes** e cartões no assistente |
| **Preparar o mês** da carteira: conferências em código por cliente viram propostas e uma lista travado / para aprovar / pronto (manual ou agendado) | `backend/src/preparo.rs`, página **Agentes** |
| **Rotinas em português**: a IA traduz o pedido num plano de blocos de um catálogo fixo; o código descreve, o contador salva e o agendador executa | `backend/src/rotinas.rs`, página **Agentes** |
| Cada chamada à IA fica registrada (origem, tempo, parada, ferramentas, tokens, custo, erro) | página **Agentes** e `GET /api/ia/registro` |
| **Oportunidades da carteira em R$**: fator R (economia no Simples, já descontado o INSS do pró-labore), despesas acima do padrão (tendência anualizada; mês isolado só "a conferir") e recebíveis vencidos, cada uma com a conta passo a passo e o texto para o cliente; o escritório decide, e o Piloto soma o que foi levado ao cliente | `motor/src/oportunidades.rs`, página **Oportunidades** e cartão no **Painel** |
| **DAS possivelmente pago a mais**: os itens das notas mostram o que já veio com ICMS-ST, PIS/Cofins monofásicos ou ISS retido; o motor refaz o DAS com as receitas separadas, compara com o lançado nos últimos cinco anos e diz quanto pedir de volta, a quem (Receita, Estado, município), com a conta aberta | `motor/src/segregacao.rs`, página **Impostos e cenários** |
| **Reforma tributária no Simples**: ficar com IBS/CBS no DAS ou recolher por fora a partir de 2027, com custo para a empresa, crédito para os clientes empresa, a conta passo a passo e a lei citada (LC 214/2025, arts. 41 § 3º, 47 § 9º e 519) com link oficial; alíquotas editáveis, a conferir com especialista tributário. Vendas a empresas medidas pelos compradores (CNPJ ou forma jurídica no nome), com faixa para os sem identificação. **Decisão da janela** (a próxima é março de 2027, para julho a dezembro): cada cliente do Simples da carteira com a indicação, a economia ou o crédito no semestre e "confirmar com o cliente" quando a indicação depende das vendas | `motor/src/reforma.rs`, cartão em **Impostos e cenários** e em **Oportunidades** |
| **Resposta na hora, sem IA**: pergunta direta sobre um número do mês ("qual foi a receita de outubro?") é respondida pelo motor em milissegundos, com os números conferidos; o resto vai para a IA, cujo texto aparece enquanto é escrito e só vira resposta depois da conferência | `motor/src/respostas.rs`, `backend/src/ia/agente.rs` |
| **Diagnóstico do cliente**: um relatório por cliente, no nome do escritório: capa com o valor encontrado, resumo, plano de ação com prazos, cada ponto com gráfico e próximo passo, e a conta de cada número no anexo; imprime em A4, salva em PDF e copia em texto (descartadas ficam de fora; os avisos ao escritório não vão para o cliente) | `backend/src/diagnostico.rs`, página **Diagnóstico do cliente** |
| **Relatório do mês para o cliente**: o fechamento sai em Excel (Resumo, DRE, O que mudou e Lançamentos, com os totais em fórmula) e em folha A4 para imprimir ou salvar em PDF. Mês não aprovado sai marcado como prévia em toda aba e página, e o cliente final só baixa mês aprovado | `dados/src/relatorio.rs`, `frontend/src/components/FolhaFechamento.tsx`, página **Fechamento** |
| **Piloto medido em código**: mês zero, minutos declarados na revisão, revisados sem edição, aprovação de propostas e ocorrências; veredito continuar / ajustar / parar (sem amostra, "sem dados", nunca "atingiu"; o custo da IA por CNPJ aparece à parte, fora do veredito); **fechamentos a mais por mês com a mesma equipe** e os honorários que cabem nesse tempo, com a conta e um cenário conservador (p75); **preço por cliente fechado**: o valor do tempo poupado por cliente (custo da hora dito pelo escritório), o teto do preço (o menor entre o valor conservador e o que já pagam às plataformas), o que fica com o escritório e o extrato dos clientes fechados no período (fechamento revisado), que é a lista da cobrança | `backend/src/piloto.rs`, página **Piloto** (sócio) |

## O que a v1 entrega

| Bloco | O que mudou |
|---|---|
| Dados entrando sozinhos | Sincronização agendada por fonte (manual, de hora em hora, diária), com nova tentativa espaçada após falha e **saúde de cada fonte** (em dia, desatualizada, com erro) |
| Escritórios e segurança | Login (argon2id), sessões, papéis **sócio / analista / cliente**, cada escritório só enxerga os próprios clientes (inclusive no SQL que a IA gera), bloqueio após 5 tentativas, **auditoria** de ações e **LGPD** (exportar e excluir os dados de um cliente) |
| Contábil ↔ FP&A | **Plano de contas** editável (categoria → linha da DRE), **fechamento revisado** (rascunho → revisado: congela, vira o realizado do FP&A e é o que o cliente vê), **orçamento por planilha** (CSV/XLSX) e **sazonalidade** na projeção com 24+ meses |
| Portal e avisos | O cliente final entra com acesso próprio e vê só a empresa dele e os fechamentos revisados; revisar um fechamento põe o aviso por e-mail numa **caixa de saída** (envio pluga um `Enviador`) |
| IA que não se repete | O fechamento lembra o mês anterior: o que persiste aparece como **recorrente** em vez de repetido; a IA recebe essa memória. **Carteira** do escritório ordena os clientes pelos sinais que pedem atenção |
| Contabilidade em partidas dobradas | Cada título vira lançamentos de **diário** (competência contra Clientes/Fornecedores, pagamento contra o banco, juros e descontos na diferença), com **balancete de verificação**, **razão** por conta e conferências que provam que tudo fecha: débitos = créditos, ativo = passivo + PL + resultado, resultado = DRE, Clientes e Fornecedores = títulos em aberto. Gerado em código, nunca digitado, então nunca fica fora de sincronia. **Exportação para o Domínio**: com o fechamento revisado, o mês sai num arquivo no leiaute de lote do Domínio (um lote por par débito/crédito), com de-para das contas para o código reduzido (uma vez por cliente), conferência de totais e aviso quando o mês já foi exportado. **As regras de lançamento precisam ser validadas por um contador antes de uso fiscal** |
| Checklist de fechamento | Por cliente e mês: itens com **prazo em dia útil** (feriados nacionais), **responsável** e **R$ em jogo**. Onze conferências **automáticas** se recalculam a cada abertura (fontes em dia, duplicidades, categorias, plano de contas, conciliação, qualidade dos dados, balancete, papéis de trabalho revisados, pedidos ao cliente, fechamento gerado e revisado) e se concluem sozinhas quando passam; aceitar uma que falha exige nota (ressalva). Itens manuais e avulsos, **modelo do escritório** editável pelo sócio e visão da **carteira** (atrasados e R$ por cliente). **Transição da reforma** no fechamento do último mês de PIS/Cofins, fevereiro de 2027 (data do acordo no STF, falta o Plenário; Lucro Presumido e Real): o último PIS/Cofins, o saldo credor, a retenção nas notas de serviço que deve cair de 4,65% para 1% e a primeira CBS contra o PIS/Cofins de hoje, cada item com o valor e a conta |
| Papéis de trabalho | Uma folha por conta do ativo, passivo e PL no fim do mês: **saldo contábil = documento + itens de conciliação + diferença não explicada**. O documento sai da base quando ela o tem: **extrato** nos bancos (com os itens encontrados sozinhos: movimento sem lançamento, pagamento sem movimento, valores em trânsito entre meses e conciliados em outra conta) e **títulos em aberto** em Clientes e Fornecedores (com aging por vencimento e maiores saldos). Nas demais, a equipe informa o documento. **Preparado** por uma pessoa e **revisado** por outra; se um número muda depois, o papel fica desatualizado. Entra no checklist como conferência automática |
| Ajustes do fechamento | O **agente de fechamento** confere o mês em código e propõe os lançamentos de ajuste, cada um com o valor, o **efeito no resultado** e de onde veio o número: **movimento do extrato sem lançamento** (tarifa, IOF, juros, rendimento) vira lançamento quitado e conciliado, com a categoria do histórico do cliente ou das palavras do extrato, criando a conta quando falta ("Tarifas bancárias"); **conciliar** com título pago compatível; **pôr na conta** o título pago sem conta bancária; **provisionar** a despesa que veio nos 3 meses anteriores e não veio no mês (mediana dos 3, só com o mês encerrado); **estornar a provisão** quando a despesa real chega. Transferências entre contas ficam de fora. Nada entra no livro sem aprovação; recusado não volta; aprovado pode ser desfeito até o fechamento ser revisado. Também roda no **Preparar o mês** |
| Escala e operação | **Agregado mensal** mantido por gatilhos (até 10× mais rápido em 1 milhão de lançamentos), endpoint de **operação**, **Dockerfile** e **backup** com o servidor no ar |

### Pré-lançamento

| Bloco | O que mudou |
|---|---|
| Centavos exatos | Todo valor é gravado arredondado ao centavo e toda soma de dinheiro é feita em **inteiros** (10 mil × R$ 0,10 = R$ 1.000,00 exatos) |
| Contas | **Convite** por e-mail, **esqueci a senha**, **segundo fator** (aplicativo autenticador, obrigatório para sócio com `EXIGIR_2FA_SOCIO=1`, com 10 **códigos de recuperação** de uso único para quem perder o celular, e o sócio pode zerar o de alguém da equipe) e **cadastro** de escritório (`CADASTRO_ABERTO=1`); e-mails por caixa de saída com webhook ou arquivo |
| Fila de fechamentos | **Gerar todos** de uma vez, **dia automático** do mês, fila na ordem de trabalho, **edição do texto** com histórico e nova conferência dos números |
| Higiene dos dados | **Sugestão de categoria** pelo histórico e **conciliação assistida** com pontuação explicada; nada muda sem aceite |
| Número com recibo | Cada valor da DRE abre os lançamentos que o compõem e o **registro original** da fonte; **ponte do resultado** mês a mês, fechando ao centavo; **por que mudou**: a variação em causas (vendas, valor médio, custo fora da proporção, contas) com a conta e a mensagem pronta para o cliente |
| Caixa de 13 semanas | Semana a semana, o que entra e sai e o saldo previsto: títulos com o atraso típico de cada cliente, contas mensais e frequentes do histórico. "Vai faltar R$ X na semana de dd/mm", o que cobre a falta e a regra de cada valor; o risco aparece nas Oportunidades |
| Comparação por CNAE | A empresa contra as do mesmo CNAE (carteira do escritório, rede opcional entre escritórios com reciprocidade): margem bruta, despesas e margem líquida contra mediana e quartis, e quanto sobraria por mês na mediana, com a conta. Grupo mínimo de 5 empresas, nenhuma identificada; na demo, base fictícia marcada |
| Ledvia no Claude (MCP) | Chave pessoal em "Minha conta" e um comando: o Claude Code (ou outro cliente MCP) passa a consultar a carteira com as mesmas ferramentas do assistente, números do motor e conta à mostra. Só leitura, mesmo escopo do usuário, revogável na hora e auditado |
| Pedidos pelo WhatsApp | O cliente recebe no WhatsApp "faltam 16 itens (R$ 6.991,20 sem explicação)" e um link sem senha; responde item por item, com foto do comprovante, e o escritório vê o valor explicado subir. Itens iguais (a tarifa de todo mês) se respondem de uma vez; lembretes com o que ainda falta |
| Memória do escritório | O contador anota o motivo de uma causa ("troca do forno, não se repete"); a anotação volta quando a conta mexer de novo, vai para a IA como contexto e o motor mostra o **resultado sem o que não se repete**, com a conta. O cliente não vê |
| Impostos e cenários | **DAS do Simples** estimado (LC 155/2016, fator R) com a conta passo a passo e **simulação "e se"** com ponto de equilíbrio; o agente usa as mesmas funções |
| Pedidos ao cliente | O motor separa o que só o cliente sabe responder, o escritório edita e **aprova**, o cliente **responde no portal** |
| Operação | Alerta ao sócio quando uma fonte falha, **valor entregue** (aprovados sem edição, horas poupadas, custo da IA), **restauração de backup** ensaiada e **avaliação com a IA real** |

## Estrutura

```
contabil-ia/
├── dados/      camada de dados (crate Rust `dados`)
│   ├── migrations/   schema em camadas: bruto → padronizado → analítico (+ aplicação e acesso)
│   ├── src/fontes/   plugins de fonte: planilha, ofx, notas_xml, omie, conta_azul, bling
│   ├── src/pipeline.rs   ingestão: extrai → grava bruto (versionado) → normaliza → upsert → concilia
│   ├── src/agenda.rs     sincronização agendada e saúde das fontes
│   ├── src/metricas.rs   métricas determinísticas (DRE, caixa, vencidos, qualidade)
│   ├── src/fpa.rs        FP&A: orçado × realizado, projeção (com sazonalidade), orçamento por planilha
│   ├── src/plano_contas.rs  de-para categoria → grupo da DRE
│   ├── src/carteira.rs   sinais e prioridade de cada cliente
│   ├── src/calculadora.rs   a calculadora que a IA usa
│   ├── src/formulas.rs   catálogo de fórmulas
│   ├── src/agregado.rs   conferência do agregado mensal
│   ├── src/avisos.rs     caixa de saída de avisos
│   └── src/lgpd.rs       exportar e excluir dados de um cliente (`lgpd/inventario.rs`: o destino de cada tabela)
├── backend/    API HTTP + agente de IA (crate Rust `backend`, axum)
│   ├── src/acesso.rs     login, sessões, papéis, autorização por rota, auditoria
│   └── src/ia/           agente, ferramentas, guarda de SQL, regras da IA, fechamento
├── frontend/   React + TypeScript (Vite)
├── decisao/    motor enxuto da calculadora pública (WebAssembly de 142 KB com gzip)
├── site/       páginas públicas estáticas; decisao-de-marco/ é a calculadora da decisão do Simples
├── scripts/    carga e medição de desempenho, backup, montagem e teste do site
├── docs/       estratégia, contrato da API, manual de marca e o PDF "como funciona"
└── design/     exploração visual anterior (a marca atual está em docs/MARCA.md)
```

### Camadas de dados

| Camada | Tabelas | Para quê |
|---|---|---|
| Bruto | `fontes`, `ingestoes`, `registros_brutos` | Payload original de cada fonte, versionado por hash. Auditoria e reprocessamento sem chamar a fonte de novo |
| Padronizado | `lancamentos`, `movimentos_bancarios`, `notas_fiscais`, `categorias`, `contas_bancarias`, `contrapartes` | Modelo contábil único, com linhagem (`bruto_id`) até o registro de origem |
| Analítico | `agregado_mensal` (gatilhos), `vw_lancamentos`, `vw_dre_mensal`, `vw_dre_agregada`, `vw_fluxo_caixa_mensal`, `vw_titulos_abertos` | O que o painel, o FP&A, o agente e o fechamento consultam |
| Aplicação | `fechamentos`, `orcamentos`, `conversas`, `escritorios`, `usuarios`, `sessoes`, `auditoria`, `avisos` | Fechamentos (rascunho/revisado), orçamento, conversas auditáveis, acesso e avisos |

Para uma fonte nova, crie um plugin em `dados/src/fontes/` com `extrair` (traz registros
brutos) e `normalizar` (bruto → padronizado) e registre no catálogo. O plugin não escreve SQL.
Inclua o ERP novo nos testes de contrato (abaixo).

**Contrato dos conectores.** Os conectores leem os campos pelo nome que a API usa hoje. Se o ERP
renomear um campo, nada dá erro: o título só chega sem categoria, ou todo título vira "aberto". Por
isso há duas proteções:
- **No teste** (`dados/tests/contratos.rs`): para cada ERP, `tests/contratos/<erp>.json` guarda
  respostas no formato da API. O teste roda o conector de verdade contra um servidor simulado e
  compara a leitura inteira com `<erp>.esperado.json`. Mudança na leitura aparece no diff do commit
  (regravar: `ATUALIZAR_CONTRATOS=1 cargo test -p dados --test contratos`). Ao montar esses
  testes, apareceu um bug: o caminho `categorias.0.id` não descia em lista, e **todo título da
  Conta Azul chegava sem categoria**. Corrigido.
- **Em produção** (`dados::contrato`): cada envio de API grava o perfil, a fração dos títulos com
  categoria, vencimento, cliente/fornecedor, conta, documento, situação diferente de "aberto" e
  data de pagamento dos pagos. Campo que vinha em 80% ou mais dos títulos (mediana dos últimos 5
  envios) e chega em 10% ou menos, ou situação que some de vez, é quebra de contrato. Nesse caso
  o envio não é aplicado, nem as exclusões: os dados de antes ficam. A fonte fica com erro dizendo
  o campo, e na sincronização agendada os sócios recebem e-mail. O envio fica na camada bruta. Se
  a mudança for esperada, o botão "A mudança é esperada: aplicar" em Fontes reprocessa e recomeça a
  referência. Envios com menos de 20 títulos não são julgados.

**Excluído na origem.** Quando o ERP apaga uma conta, ela não vem mais na API, e sem cuidado
continuaria na DRE para sempre. O conector declara as janelas que trouxe por completo
(`Extracao.janelas_completas`: entidades, campo de data, de/até). Depois da leitura, o que está
na base dentro da janela e não veio sai das contas (status cancelado) e fica registrado em
`exclusoes_origem` com o status anterior. Se voltar a aparecer, volta sozinho; o escritório pode
desfazer. Freio contra falha da fonte: se sumir mais de 30% da janela (mínimo 5), nada muda e a
tela pede confirmação.

**Sincronização agendada incremental** (`dados::agenda`). Cada sincronização agendada de um ERP
busca:
- **Janela quente:** dos últimos 35 dias até 13 semanas à frente. Os títulos a vencer entram, e o
  caixa das 13 semanas não depende de sincronização manual.
- **Cadastros** (categorias, contas, pessoas): listas inteiras, sem filtro de data, só uma vez por
  dia. Antes vinham em toda sincronização: com 3 mil pessoas (30 páginas), uma fonte de hora em
  hora economiza perto de 700 chamadas por dia. Se um título chegar apontando para um cadastro que
  a Ledvia ainda não tem, a próxima sincronização traz os cadastros sem esperar o dia.
- **Varredura de um mês antigo** (Conta Azul e Bling): o mês mais antigo que ainda tem título em
  aberto na Ledvia e não foi varrido nas últimas 24 h. Um título vencido há meses e pago hoje tem
  o vencimento fora da janela quente; sem a varredura, ficaria "aberto" para sempre. A varredura
  também declara a janela completa, então exclusões nesse mês são detectadas.

Registro que não mudou não é regravado (a camada bruta compara o hash). A sincronização manual
segue trazendo tudo do período pedido, com os cadastros. O filtro "alterado desde" de cada ERP
deixaria isso ainda mais leve, mas os parâmetros precisam ser conferidos na documentação e numa
conta real antes de usar.

**Conferência de qualidade.** Depois de cada leitura, `dados::conferencia` roda regras em código e
grava o resultado em `conferencias_dados`, cada achado com o valor em R$ e a conta: o extrato não
fecha com o saldo que o banco informa no OFX (ou falta o saldo inicial, com a sugestão que fecha),
datas impossíveis, valor fora do padrão da conta, mês que veio incompleto, nota fiscal sem receita
lançada, receita de nota cancelada e totais mensais fora de sincronia. Leva 0,25 s no cliente de 200 mil lançamentos.

**Notas fiscais.** `dados::fontes::notas_xml` lê NF-e, NFC-e e NFS-e (nacional, ABRASF, São Paulo,
Bauru, IPM e SOAP) com os eventos de cancelamento, em XML soltos ou num `.zip`, vários por envio. A
venda e a compra saem do CFOP de cada item e do CNPJ do cliente; os itens ficam agrupados por CFOP,
NCM, CSOSN e CST. A tela **Notas fiscais** liga cada nota à receita lançada (`motor::fiscal`) e
mostra, em R$, nota sem receita, receita sem nota, receita de nota cancelada e valor diferente, com a
conta que fecha a diferença ao centavo. O leitor do app e o da calculadora dão o mesmo resultado nas
763 notas do acervo de XML públicos (`scripts/site/acervo-xml`).

**Saúde dos dados** (tela do escritório). Junta, por cliente, as fontes com erro ou paradas, os
achados da conferência e as exclusões suspensas, com o R$ em jogo e o estado do backup. Só lê o que
já foi calculado: 4 ms para a carteira com o cliente de 200 mil lançamentos. Os sócios recebem
**um e-mail por episódio** (tabela `alertas_dados`): achado grave novo na conferência (um e-mail
com todos), lançamentos que somem da fonte de uma vez, fonte parada (verificado de hora em hora).
Fonte com erro já avisa na própria falha. Quando o problema se resolve, o episódio fecha. Se
voltar, avisa de novo.

## Como rodar

Pré-requisitos: Rust ≥ 1.95 e Node ≥ 20.

```bash
# 1. Credencial da IA (opcional: sem ela, o fechamento roda em "modo regras")
ant auth login            # ou: export ANTHROPIC_API_KEY=...

# 2. Back-end (porta 8080; cria contabil.db e aplica as migrações)
cargo run -p backend

# 3. Front-end (porta 5173, proxy /api → 8080)
cd frontend && npm install && npm run dev
```

Abra http://localhost:5173. No primeiro acesso, crie o escritório e o seu usuário (sócio);
depois clique em **Carregar dados de demonstração**: 4 empresas fictícias com 12 meses de dados
ingeridos pelo pipeline real, e a tela abre em **Oportunidades** com o total que o código encontrou em reais na carteira. Em **Equipe e acesso**, crie acessos de analista ou de cliente.

**Demonstração pública (página estática):** `scripts/demo/gravar.cjs` grava as respostas do servidor com a
carteira ampliada (`POST /api/demo?carteira=ampliada`, 16 empresas fictícias) e `scripts/demo/montar.sh`
monta `frontend/dist-demo`. `CONTATO=https://…` liga o botão "Conversar 20 minutos". A gravação para se o
fechamento e a explicação de qualquer mês mostrarem resultados diferentes.

**Um binário só:** depois de `cd frontend && npm run build`, o `cargo run -p backend` também
serve o front-end em http://localhost:8080.

### Docker

```bash
docker build -t ledvia .
docker run -p 8080:8080 -v ledvia-dados:/dados \
  -e CHAVE_CREDENCIAIS="$(openssl rand -base64 32)" -e ANTHROPIC_API_KEY=... ledvia
```

### Backup

**Réplica fora do servidor (produção).** A imagem traz o [Litestream](https://litestream.io)
(versão fixa, conferida por SHA-256 no build). Com `LITESTREAM_REPLICA_URL` definida, cada mudança
do banco sobe para um bucket em poucos segundos. O bucket guarda uma cópia completa por dia, por 14
dias, e a restauração pode voltar a qualquer ponto dessa janela. Se o servidor se perder, um
servidor novo com o volume vazio restaura sozinho da réplica antes de subir.

```bash
docker run -p 8080:8080 -v ledvia-dados:/dados -e CHAVE_CREDENCIAIS=... \
  -e LITESTREAM_REPLICA_URL='s3://ledvia-backup/ledvia.db?endpoint=https://<conta>.r2.cloudflarestorage.com&region=auto' \
  -e LITESTREAM_ACCESS_KEY_ID=... -e LITESTREAM_SECRET_ACCESS_KEY=... \
  -e LITESTREAM_BANCO_NOVO=1 ledvia   # LITESTREAM_BANCO_NOVO=1 só no primeiro deploy
# voltar a um ponto no tempo (servidor PARADO), num arquivo à parte:
docker run --rm -v ledvia-dados:/dados -e LITESTREAM_REPLICA_URL=... -e LITESTREAM_ACCESS_KEY_ID=... \
  -e LITESTREAM_SECRET_ACCESS_KEY=... -e LEDVIA_DB=/dados/ledvia.db ledvia \
  litestream restore -config /etc/litestream.yml -timestamp 2026-12-01T09:00:00Z -o /dados/ledvia-ponto.db /dados/ledvia.db
```

- **Sem banco local e sem réplica, o servidor recusa subir.** Assim, uma URL digitada errada
  depois de um desastre não começa um banco vazio por cima do backup bom. No primeiro deploy, use
  `LITESTREAM_BANCO_NOVO=1` uma vez. Réplica inalcançável (rede, credencial) também impede a subida.
- **Proteção do bucket:** o Litestream 0.5 não cifra do lado do cliente. Use bucket privado,
  criptografia do provedor (SSE) e uma chave de acesso só para esse bucket.
- **Tabelas do Litestream:** ele cria `_litestream_lock` e `_litestream_seq` no banco. São internas.
- **Sem a variável:** o servidor sobe e avisa no log, e a Carteira do sócio mostra "Backup só neste
  servidor". `GET /api/operacao` informa `backup.replica_externa`.

**Arquivos originais fora do banco.** As planilhas e extratos enviados (guardados para rastrear e
reler) não ficam dentro do banco: vão para um armazenamento de arquivos, endereçados pelo SHA-256
do conteúdo. O mesmo arquivo é guardado uma vez só, a leitura confere o hash e o banco guarda só
nome, tamanho e hash. Assim o banco e a réplica dele não crescem com arquivos que quase nunca são
lidos. Destino:

- `ARQUIVOS_URL`, se definida: `s3://bucket/prefixo?endpoint=...&region=...` (S3, R2, B2),
  `file:///caminho` ou `memory://` (testes). Credenciais em `ARQUIVOS_ACCESS_KEY_ID` e
  `ARQUIVOS_SECRET_ACCESS_KEY`; sem elas, valem as do Litestream.
- Sem ela e com `LITESTREAM_REPLICA_URL`: o mesmo bucket da réplica, no prefixo
  `arquivos-originais`. Assim o backup cobre os dois sem configurar mais nada.
- Sem nenhuma: a pasta `arquivos/` ao lado do banco. A tela Saúde dos dados avisa "Arquivos
  originais só neste servidor".

Bases de versões anteriores: ao subir, o servidor move os arquivos que ainda estão dentro do banco,
um por vez. Cada um é gravado, lido de volta conferindo o hash, e só então esvaziado no banco.
Também apaga do armazenamento o que nenhuma linha usa. O espaço liberado no banco é reaproveitado
pelo SQLite; para devolvê-lo ao disco, rode `VACUUM` com o servidor parado (3,6 MB → 0,6 MB no
teste com um arquivo de 3 MB). Excluir uma empresa apaga também os arquivos que só ela usava.
Armazenamento fora do ar: o resto do sistema segue normal, e só reler um arquivo responde "tente
de novo em alguns minutos".

**Retenção da camada bruta** (`dados::retencao`, uma vez por dia no agendador). Cada mudança de um
registro na fonte guarda uma versão nova do payload, e as versões antigas se acumulam. As
substituídas há mais de `RETENCAO_BRUTO_ANOS` (padrão e mínimo: 5, o prazo de revisão fiscal; a
validar com advogado e especialista fiscal) saem. O prazo conta da chegada da versão que a
substituiu. A versão atual de cada registro nunca sai, porque o recibo de cada número e o
reprocessamento dependem dela, nem nada que a camada padronizada use. O "agora" nunca passa do
registro mais recente do banco, então um relógio errado no servidor não apaga a mais. Cada execução
fica em `retencao_execucoes`, e `GET /api/operacao` mostra a última. Medido com 1 milhão de versões
sobre o cliente de 200 mil lançamentos: 595 mil saíram em 17 s, em lotes de 5 mil. O painel do
cliente grande respondeu igual durante a limpeza (mediana de 80 ms contra 78 ms), e o banco foi de
304 MB para 154 MB depois do `VACUUM`. Com `AGENDADOR=desligado`, a retenção roda no processo que
agenda.

**Cópia local** (complementar, no mesmo disco: não protege contra a perda do servidor):

```bash
# backup consistente com o servidor no ar (mantém as 14 últimas cópias):
docker exec <container> ledvia-backup /dados/ledvia.db /dados/backups 14
# restaurar (com o servidor PARADO; o banco atual fica guardado como .antes-<data>):
docker run --rm -v ledvia-dados:/dados ledvia ledvia-restaurar /dados/backups/ledvia-<data>.db /dados/ledvia.db
```

**Ensaios:** `sh scripts/testar-backup.sh` (cópia local) e `sh scripts/testar-replica.sh`
(precisa do `litestream` no PATH e do binário release). O segundo sobe o servidor real sob o
Litestream, grava, derruba tudo com `kill -9`, apaga o disco e confere que um servidor novo
restaura o dado. Depois grava de novo, perde o disco de novo e restaura de novo. Por fim, confere
que, com a URL errada, o servidor recusa subir vazio. Com `REPLICA_URL` e `REPLICA_ERRADA`, o mesmo
ensaio roda contra um bucket S3 de teste.

### Serviços externos (planos grátis)

Três serviços com plano grátis cobrem e-mail, erros e backup. Cada um liga só com as variáveis
dele; sem elas, o Ledvia funciona como antes. Os limites abaixo são os dos planos quando isto foi
escrito: confira na hora de criar a conta.

- **Resend (e-mail, cerca de 3 mil por mês).** Crie a conta, adicione o domínio e copie os
  registros DNS (SPF e DKIM) para o Cloudflare. Gere uma chave de API e defina `RESEND_API_KEY`,
  `EMAIL_REMETENTE="Ledvia <avisos@seudominio.com.br>"` e, se quiser, `EMAIL_RESPONDER_PARA`. Antes
  de verificar o domínio, dá para testar só com a chave: o e-mail sai de `onboarding@resend.dev` e
  só chega ao dono da conta. Se o Resend recusar (domínio não verificado, chave errada), o motivo
  fica no e-mail pendente e o envio é tentado de novo, até 5 vezes. Cobre os e-mails de conta, os
  alertas aos sócios e os avisos de pendência aos clientes.
- **Sentry (erros, cerca de 5 mil por mês).** Crie um projeto do tipo Rust e defina `SENTRY_DSN`.
  Vão os erros do servidor (todo 500), os pânicos e os erros da tela: a tela manda para
  `/api/publico/erros-tela` (até 30 por minuto), e o servidor repassa. Não há SDK de terceiro no
  navegador. Antes de sair, `backend/src/observabilidade.rs` remove o corpo da requisição, o
  usuário e o IP, e troca e-mail, CPF/CNPJ, telefone, token e valor em R$ por marcadores. Cada
  evento tem cerca de 2 KB. Uma tela que quebra mostra "Esta tela teve um problema" com um botão
  para recarregar, e o resto do app continua de pé.
- **Cloudflare R2 (backup e arquivos, cerca de 10 GB e sem cobrança de download).** Crie um
  bucket privado e um token de API do R2 com acesso só a ele. Na imagem Docker, defina
  `R2_CONTA` (id da conta), `R2_BUCKET`, `R2_ACCESS_KEY_ID` e `R2_SECRET_ACCESS_KEY`: o
  `iniciar.sh` monta `LITESTREAM_REPLICA_URL`
  (`s3://<bucket>/ledvia.db?endpoint=https://<conta>.r2.cloudflarestorage.com&region=auto`) e os
  arquivos originais vão para `arquivos-originais/` no mesmo bucket. Testado com um S3 simulado e
  `region=auto`: réplica, restauração e arquivos. Falta o teste contra o R2 de verdade.
- **Cloudflare DNS.** Aponte o domínio para o servidor e coloque nele os registros do Resend.

### Variáveis de ambiente

| Variável | Padrão | Descrição |
|---|---|---|
| `DATABASE_URL` | `sqlite://contabil.db?mode=rwc` | Banco SQLite |
| `PORT` | `8080` | Porta HTTP |
| `FRONTEND_DIST` | `../frontend/dist` | Pasta do front-end compilado |
| `MODELO_IA` | `claude-opus-5-5` | Modelo do agente e do fechamento |
| `ANTHROPIC_API_KEY` | — | Ou um perfil do `ant auth login` |
| `CHAVE_CREDENCIAIS` | gerada em `.chave_credenciais` em dev | Chave (base64, 32 bytes) que cifra as credenciais dos ERPs e o certificado A1 dos clientes. **Obrigatória em produção** |
| `NOTAS_GOV_AMBIENTE` | produção | `homologacao` usa os endereços de teste da SEFAZ e do Ambiente Nacional da NFS-e (notas direto do governo) |
| `ICP_BRASIL_CA` | — | Caminho de um PEM com as raízes da ICP-Brasil, se o servidor do governo não for aceito pelas raízes do sistema |
| `AGENDADOR` | ligado | `desligado` desativa a sincronização agendada |
| `APP_URL` | `http://localhost:5173` | Endereço público, para os links dos e-mails |
| `RESEND_API_KEY` | — | E-mail pelo Resend (tem precedência sobre o webhook e a pasta) |
| `EMAIL_REMETENTE` / `EMAIL_RESPONDER_PARA` | remetente de teste do Resend / — | Remetente de um domínio verificado no Resend, ex.: `Ledvia <avisos@seudominio.com.br>`. Sem ele, só o dono da conta Resend recebe |
| `SENTRY_DSN` / `SENTRY_AMBIENTE` | — / `producao` | Rastreamento de erros do servidor e da tela (sem dados pessoais) |
| `R2_CONTA` / `R2_BUCKET` / `R2_ACCESS_KEY_ID` / `R2_SECRET_ACCESS_KEY` | — | Atalho do Cloudflare R2 na imagem Docker: monta a réplica do banco e o destino dos arquivos |
| `EMAIL_WEBHOOK_URL` / `EMAIL_WEBHOOK_TOKEN` | — | Envio de e-mail por webhook (`POST {para, assunto, texto}`), para ligar ao provedor escolhido |
| `EMAIL_DIR` | — | Alternativa de desenvolvimento: grava cada e-mail como `.eml` |
| `WHATSAPP_TOKEN` / `WHATSAPP_PHONE_NUMBER_ID` | — | Cloud API do WhatsApp Business: com as duas, pedidos e lembretes saem sozinhos pelo WhatsApp. Sem elas, o botão abre o WhatsApp com a mensagem e o link prontos |
| `WHATSAPP_TEMPLATE` / `WHATSAPP_IDIOMA` / `WHATSAPP_API_URL` | `ledvia_pedido` / `pt_BR` / `https://graph.facebook.com/v23.0` | Modelo aprovado na Meta (uma variável no corpo, `{{1}}`, que recebe a mensagem inteira) |
| `WHATSAPP_APP_SECRET` / `WHATSAPP_VERIFY_TOKEN` | — | Webhook `/api/publico/whatsapp`: assinatura das entregas e verificação do endereço (respostas pelo WhatsApp entram no pedido) |
| `CADASTRO_ABERTO` | desligado | `1` permite que um escritório novo se cadastre sozinho |
| `EXIGIR_2FA_SOCIO` | desligado (`1` na imagem Docker) | Sócio só usa o sistema com segundo fator ativo |
| `LITESTREAM_REPLICA_URL` | — | Réplica do banco fora do servidor (imagem Docker); ver Backup |
| `LITESTREAM_ACCESS_KEY_ID` / `LITESTREAM_SECRET_ACCESS_KEY` | — | Credenciais do bucket da réplica |
| `LITESTREAM_BANCO_NOVO` | — | `1` só no primeiro deploy: permite começar sem réplica |
| `RETENCAO_BRUTO_ANOS` | `5` (mínimo 5) | Versões substituídas da camada bruta saem depois deste prazo; ver Backup |
| `ARQUIVOS_URL` | o bucket da réplica (`arquivos-originais`), senão `arquivos/` ao lado do banco | Onde ficam as planilhas e extratos originais; ver Backup |
| `ARQUIVOS_ACCESS_KEY_ID` / `ARQUIVOS_SECRET_ACCESS_KEY` | as do Litestream | Credenciais do bucket dos arquivos |
| `MINUTOS_POUPADOS_POR_FECHAMENTO` | `120` | Premissa do "horas poupadas" na tela da carteira |

## Testes

```bash
# o GitHub roda tudo isto a cada push: .github/workflows/testes.yml
cargo test --workspace     # inclui as avaliações (números e repetição) e os testes de acesso
cd frontend && npm test && npm run build
node scripts/telas/percurso.cjs   # na raiz: abre todas as telas em 1366 e 390 px (precisa do "cargo build -p backend")
sh scripts/testar-backup.sh

# calculadora pública (site/decisao-de-marco), no Chromium com notas fictícias:
scripts/site/montar-decisao.sh
python3 scripts/site/gerar-notas-teste.py /tmp/notas
node scripts/site/testar-decisao.cjs /tmp/notas        # inclui 20 mil NF-e lidas em paralelo
node scripts/site/testar-inflar.mjs /tmp/notas/*.zip   # descompactador do .zip contra o zlib
node scripts/site/testar-leitura.mjs                   # NFS-e de cada leiaute, substituição, DPS, CT-e (fictícios)
# conferência contra XML reais e públicos (baixa do GitHub; veja scripts/site/acervo-xml/LEIA-ME.md)

# avaliação com a IA de verdade (custa tokens; grava avaliacao-<data>.json):
ant auth login   # ou export ANTHROPIC_API_KEY=...
cargo run -p backend --bin avaliar
cargo run -p backend --bin avaliar_leitura -- --ia   # leitura de planilhas pela IA, contra o gabarito
```

## Desempenho (medido: binário release, SQLite, requisições em sequência)

| Volume por cliente | Painel | FP&A | Fechamento (regras) |
|---|---|---|---|
| Demo (~400 lançamentos) | 2,0 ms | 3,5 ms | 5,0 ms |
| 100 mil lançamentos | 40 ms | 35 ms | 61 ms |
| 1 milhão de lançamentos | 0,34 s | 0,31 s | 0,61 s |

Mediana (p50), com o agregado mensal da v1. Antes dele, em 1 milhão: painel 1,7 s e FP&A
3,2 s. A **carteira** (todos os clientes de uma vez) leva 0,4 s com 1,1 milhão de
lançamentos no escritório. Reproduza com `scripts/bench/carga.py` e
`LEDVIA_TOKEN=... scripts/bench/medir.py`. A resposta do chat depende do modelo de IA e não
está nesta tabela.

**Todas as rotas de leitura** (`scripts/bench/rotas.py`, que repete cada rota que a demo grava,
no cliente da demo e num cliente com 200 mil lançamentos):

| Rota (200 mil lançamentos) | Antes | Depois | O que mudou |
|---|---|---|---|
| Duplicidades entre fontes | **travava** (O(n²)) | 30 ms (uma fonte), 75 ms (duas) | índice pelo valor em centavos; com uma fonte só, nem cruza; com mais, parte das fontes menores (`CROSS JOIN` fixa a ordem: sem ele, 0,9 s) |
| Sugestões de categoria / rascunho de pedido | 3,3 s (1,9 s com um lançamento sem categoria) | 3 ms | histórico só das contrapartes e das chaves de descrição pendentes; a chave fica guardada (`chave_descricao`, calculada na importação) |
| Decisão da janela da reforma (carteira) / simulador da reforma | — (nova) | 60 ms / 54 ms | uma leitura por cliente (receita, compras e vendas por comprador de 12 meses) e as três simulações em memória; medido com 130 mil receitas na janela |
| Plano de contas | 0,48 s (já na demo) | 3 ms | soma pelo agregado mensal em vez de subconsulta por categoria |
| Caixa de 13 semanas | 1,2 s, 5,4 MB | 0,17 s, 36 KB | títulos lidos em lote; 40 maiores por semana e o resto somado |
| Oportunidades do cliente (mês atual) | 1,4 s | 0,22 s | títulos lidos em lote |
| Oportunidades da carteira (5 clientes) | 1,6 s | 0,22 s | lote + clientes em paralelo |
| Painel, FP&A, por que mudou, recibos | 0,05–0,26 s | 0,05–0,15 s | — |

**Notas e DAS em volume** (100 mil lançamentos, 40 mil notas e 120 mil itens; `carga.py <banco> 100000 "Carga" 40000`):

| Rota | Antes | Depois | O que mudou |
|---|---|---|---|
| Notas fiscais do mês | 304 ms | 84 ms | notas e receitas lidas em lote |
| DAS com as receitas separadas (24 meses) | 399 ms | 297 ms | itens em lote, soma no Rust em vez de `GROUP BY` de sete textos |
| Soma de 34 rotas de leitura (200 mil lançamentos) | 1.130 ms | 837 ms | `mmap_size` de 256 MB: o cache padrão do SQLite, de 2 MB, relia as páginas |

Um .zip com 5.000 XML de NF-e entra em 1,4 s, do envio à gravação. Na empresa da demo, essas telas levam de 5 a 7 ms.

**Leitura em lote** (`dados::util::de_json_em_lote`): o sqlx entrega cada linha do SQLite por um
canal, cerca de 16 µs por linha. Com 30 mil títulos isso dá 500 ms, enquanto o SQLite acha as
linhas em 15 ms. Leituras grandes pedem uma linha só, com `json_group_array(json_array(...))`, e
o Rust lê o JSON: 40 ms. Use o mesmo padrão em qualquer leitura nova de milhares de linhas.

**Contabilidade** (200 mil lançamentos): balancete em 12 ms, razão em 50–90 ms (até 23 meses),
diário de um mês em 60 ms. **Checklist de fechamento**: 50 ms por cliente e 84 ms a carteira
inteira (cinco clientes, um deles com 200 mil lançamentos). **Papéis de trabalho**: a lista em 12 ms e
a folha com aging em 75 a 105 ms no cliente de 200 mil. **Ajustes do fechamento**: o painel do mês em 30 a 40 ms no cliente de 200 mil. O balancete sai do **agregado contábil** (migração 0045, mantido por
gatilhos: uma linha por tipo × categoria × conta bancária × mês de competência × mês de pagamento
× situação). O razão tira saldo e totais desse agregado e lê só os títulos que mexem na conta,
mês a mês, até encher a página. Montar a contabilidade a partir de todos os títulos levava 5 s.
O teste `dados::contabil` confere, em todas as empresas e meses da demo, que o resultado é
idêntico, linha a linha, ao da contabilidade montada com todos os títulos.

Hoje nenhuma rota de leitura passa de 230 ms, nem no cliente de 200 mil lançamentos; na demo
ficam todas abaixo de 75 ms, menos a carteira de oportunidades (0,22 s, porque soma o cliente
grande).

**Índices** (revisados na migração 0040, medindo o plano de todas as consultas que o servidor
executa no cliente de 200 mil lançamentos). Saíram três que eram o começo exato de outro índice.
Os de `lancamentos` ocupam o dobro da tabela (40 MB para 18 MB) e ficam todos, porque cada um tem
uso medido. O que parece sobrar, `(cliente, tipo, valor)`, não é usado pelo código, mas atende o SQL
do assistente ("despesas acima de R$ 10 mil"): sem ele, a consulta passa de 0,01 ms para 80 a 160
ms. Na gravação não há ganho em tirar índices: 100 mil lançamentos levam cerca de 3 s com ou sem
eles, e o tempo vai nos gatilhos do agregado. O teste `dados::indices` recusa índice redundante novo
e confere que as consultas que justificam cada índice continuam usando-o.

## Limitações conhecidas

- O mapeamento de campos de Omie, Conta Azul e Bling segue a documentação pública e precisa
  ser validado com contas reais.
- Extrato de conta corrente do Omie (`financas/extrato`, `ListarExtrato`): **a validar com conta real**.
  A página oficial não abriu nesta rede; o serviço e os limites vieram da central de ajuda do Omie, e os
  campos (`nCodCC`, `dPeriodoInicial`, `listaMovimentos`, `cNatureza`...), de código público de
  terceiros. Falta confirmar: paginação (não encontramos), o texto de `cOrigem` nas transferências, os
  valores de `cSituacao` (descartamos "Previsto" e "Atrasado") e se `nCodLancamento` é único na conta.
  É o registro do ERP, não o do banco: entra em `movimentos_bancarios` com `origem = 'erp'`, não
  concilia, não soma no caixa e não vira receita nem despesa. Lançamento apagado ou que voltou a
  previsto no Omie continua gravado, e nenhuma tela mostra essas linhas ainda.
- Exclusões na origem: cobrem Conta Azul e Bling (contas a receber e a pagar por vencimento). No
  Bling, contas a receber usam `tipoFiltroData=V`, a validar com conta real. Omie fica de fora: o
  filtro de data da API não garante a janela completa por vencimento.
- Varredura de meses antigos com título em aberto: só Conta Azul e Bling, pelo mesmo motivo. No
  Omie, a janela recente usa o filtro da API, que parece ser por inclusão ou alteração; se for, as
  mudanças em títulos antigos já entram. A validar com conta real.
- As respostas de `dados/tests/contratos/*.json` seguem a documentação pública, com dados fictícios.
  Trocar por respostas gravadas de contas reais, anonimizadas, assim que houver acesso. Os limites
  do contrato em produção (80% → 10%, mínimo de 20 títulos) são de partida.
- Os limites da conferência (10× a mediana, 40% do volume, freio de 30%) são de partida e devem ser
  calibrados com dados reais.
- SQLite; os valores são gravados ao centavo e somados em inteiros. Com mais de um servidor
  de aplicação, o banco precisa ir para o Postgres: gatilhos, inventário e plano em
  `docs/POSTGRES.md`. A fila de importação já é segura com vários servidores.
- E-mail pelo Resend: testado contra uma API simulada; falta a conta, o domínio verificado e um
  envio real. Sentry e Cloudflare R2: idem, testados com serviços simulados. WhatsApp: sem conta da API, o escritório envia pelo atalho
  (mensagem e link prontos). Com a API, envio, lembretes e respostas pelo webhook foram
  testados contra uma Graph API simulada; falta testar com a conta real da Meta e aprovar
  o modelo `ledvia_pedido`.
- O agente e a explicação pela IA foram testados com o mock do SDK; a qualidade, a latência e
  o custo com credencial real se medem com `cargo run -p backend --bin avaliar`, que ainda não
  foi rodado. O mesmo vale para a leitura de planilhas pela IA (`avaliar_leitura -- --ia`).
- O conjunto de avaliação da leitura é sintético; falta medir com planilhas reais dos escritórios.
- Comparação por CNAE: sem base de mercado real. Na demo o grupo é uma base fictícia (marcada
  na tela); em produção depende de o escritório ter 5 ou mais clientes do ramo ou de a rede ter
  participantes. Os quatro indicadores usam a DRE gerencial (classificação por grupo): vale
  conferir com um contador se as categorias dos clientes estão no grupo certo antes de comparar.
  A rede entre escritórios precisa de cláusula própria no DPA antes de ser ligada.
- O DAS é estimativa gerencial (sem sublimite de ICMS/ISS, segregação de receitas ou retenções).
- Termos de uso, DPA, política de retenção e termo do piloto em `docs/lgpd/` são **minutas** para revisão jurídica.
- Calculadora pública da decisão de março (`site/decisao-de-marco/`): a leitura das notas foi
  testada com XML fictícios e conferida com 1.054 XML reais e públicos. Falta passar pela pasta de
  notas de um escritório, em especial NFS-e de prefeituras com leiaute próprio. As regras de leitura estão nos itens 24 e 25 de `docs/piloto/regras-para-validar.md`.
- O kit do piloto (`docs/piloto/`) parte de um escritório típico: as regras de cálculo listadas em
  `docs/piloto/regras-para-validar.md` valem só depois de o contador do escritório conferir.
- A imagem Docker foi construída e testada aqui com base Ubuntu 24.04 no lugar da Debian, porque
  a rede deste ambiente não alcança os pacotes do Debian. A imagem oficial (Debian) ainda precisa
  de um `docker build` onde o `deb.debian.org` responda.
