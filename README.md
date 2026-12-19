# Ledvia — v1

Analista contábil de IA para escritórios de contabilidade: junta os dados de cada cliente
(**qualquer fonte**: ERPs, planilhas, extrato bancário, XML de NF-e), organiza numa base SQL
em camadas, responde perguntas em português com um **agente** que consulta os dados (cada
passo visível, com o SQL usado), gera o **fechamento mensal explicado** de cada cliente e a
**leitura de FP&A** (orçado × realizado, projeção, indicadores e achados).

Como funciona, em PDF: [`docs/Ledvia-como-funciona.pdf`](docs/Ledvia-como-funciona.pdf)

Estratégia de produto: [`docs/ESTRATEGIA.md`](docs/ESTRATEGIA.md) · Contrato da API: [`docs/contrato-api.md`](docs/contrato-api.md) · Marca e design system: [`docs/MARCA.md`](docs/MARCA.md)

## A regra mais importante: a IA não faz contas

Todo número que a Ledvia mostra vem do **código**: SQL e Rust, com fórmulas fixas e
testadas. A IA **explica e sugere**; ela não soma, não divide, não projeta.

| Garantia | Onde |
|---|---|
| Métricas, DRE, caixa, FP&A, projeção e sinais da carteira são calculados no motor | `dados/src/metricas.rs`, `fpa.rs`, `carteira.rs` |
| Conta nova que a IA precise (soma, variação, participação) vai para a **calculadora do motor**, nunca para a cabeça do modelo | ferramenta `calcular` → `dados/src/calculadora.rs` |
| Cada número do texto da IA é **conferido** contra os resultados do motor; número sem origem volta para correção (chat) ou cai para a explicação por regras (fechamento) | `backend/src/ia/verificador.rs` |
| Catálogo público de todas as fórmulas, com o arquivo e a função exata | tela **Como calculamos** e `GET /api/formulas` (`dados/src/formulas.rs`; um teste garante que cada função citada existe) |
| Avaliação contínua: 10 meses × 3 empresas, 100% dos números conferidos | `backend/tests/avaliacoes.rs` (roda no `cargo test`) |

## O que a v1 entrega

| Bloco | O que mudou |
|---|---|
| Dados entrando sozinhos | Sincronização agendada por fonte (manual, de hora em hora, diária), com nova tentativa espaçada após falha e **saúde de cada fonte** (em dia, desatualizada, com erro) |
| Escritórios e segurança | Login (argon2id), sessões, papéis **sócio / analista / cliente**, cada escritório só enxerga os próprios clientes (inclusive no SQL que a IA gera), bloqueio após 5 tentativas, **auditoria** de ações e **LGPD** (exportar e excluir os dados de um cliente) |
| Contábil ↔ FP&A | **Plano de contas** editável (categoria → linha da DRE), **fechamento revisado** (rascunho → revisado: congela, vira o realizado do FP&A e é o que o cliente vê), **orçamento por planilha** (CSV/XLSX) e **sazonalidade** na projeção com 24+ meses |
| Portal e avisos | O cliente final entra com acesso próprio e vê só a empresa dele e os fechamentos revisados; revisar um fechamento põe o aviso por e-mail numa **caixa de saída** (envio pluga um `Enviador`) |
| IA que não se repete | O fechamento lembra o mês anterior: o que persiste aparece como **recorrente** em vez de repetido; a IA recebe essa memória. **Carteira** do escritório ordena os clientes pelos sinais que pedem atenção |
| Escala e operação | **Agregado mensal** mantido por gatilhos (até 10× mais rápido em 1 milhão de lançamentos), endpoint de **operação**, **Dockerfile** e **backup** com o servidor no ar |

## Estrutura

```
contabil-ia/
├── dados/      camada de dados (crate Rust `dados`)
│   ├── migrations/   schema em camadas: bruto → padronizado → analítico (+ aplicação e acesso)
│   ├── src/fontes/   plugins de fonte: planilha, ofx, nfe_xml, omie, conta_azul, bling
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
│   └── src/lgpd.rs       exportar e excluir dados de um cliente
├── backend/    API HTTP + agente de IA (crate Rust `backend`, axum)
│   ├── src/acesso.rs     login, sessões, papéis, autorização por rota, auditoria
│   └── src/ia/           agente, ferramentas, guarda de SQL, verificador de números, fechamento
├── frontend/   React + TypeScript (Vite)
├── scripts/    carga e medição de desempenho, backup
├── docs/       estratégia, contrato da API, manual de marca e o PDF "como funciona"
└── design/     exploração visual e telas de referência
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

## Como rodar

Pré-requisitos: Rust ≥ 1.94 e Node ≥ 20.

```bash
# 1. Credencial da IA (opcional: sem ela, o fechamento roda em "modo regras")
ant auth login            # ou: export ANTHROPIC_API_KEY=...

# 2. Back-end (porta 8080; cria contabil.db e aplica as migrações)
cargo run -p backend

# 3. Front-end (porta 5173, proxy /api → 8080)
cd frontend && npm install && npm run dev
```

Abra http://localhost:5173. No primeiro acesso, crie o escritório e o seu usuário (sócio);
depois clique em **Carregar dados de demonstração**: 3 empresas com 12 meses de dados
ingeridos pelo pipeline real. Em **Equipe e acesso**, crie acessos de analista ou de cliente.

**Um binário só:** depois de `cd frontend && npm run build`, o `cargo run -p backend` também
serve o front-end em http://localhost:8080.

### Docker

```bash
docker build -t ledvia .
docker run -p 8080:8080 -v ledvia-dados:/dados \
  -e CHAVE_CREDENCIAIS="$(openssl rand -base64 32)" -e ANTHROPIC_API_KEY=... ledvia
# backup consistente com o servidor no ar (mantém as 14 últimas cópias):
docker exec <container> ledvia-backup /dados/ledvia.db /dados/backups 14
```

### Variáveis de ambiente

| Variável | Padrão | Descrição |
|---|---|---|
| `DATABASE_URL` | `sqlite://contabil.db?mode=rwc` | Banco SQLite |
| `PORT` | `8080` | Porta HTTP |
| `FRONTEND_DIST` | `../frontend/dist` | Pasta do front-end compilado |
| `MODELO_IA` | `claude-opus-5-5` | Modelo do agente e do fechamento |
| `ANTHROPIC_API_KEY` | — | Ou um perfil do `ant auth login` |
| `CHAVE_CREDENCIAIS` | gerada em `.chave_credenciais` em dev | Chave (base64, 32 bytes) que cifra as credenciais dos ERPs. **Obrigatória em produção** |
| `AGENDADOR` | ligado | `desligado` desativa a sincronização agendada |

## Testes

```bash
cargo test --workspace     # inclui as avaliações (números e repetição) e os testes de acesso
cd frontend && npm test && npm run build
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

## Limitações conhecidas

- O mapeamento de campos de Omie, Conta Azul e Bling segue a documentação pública e precisa
  ser validado com contas reais.
- SQLite e valores monetários em ponto flutuante arredondados a 2 casas. Em escala de
  vários escritórios: Postgres com `NUMERIC`.
- Um segundo escritório ainda é criado pelo operador da plataforma (não há cadastro público).
- Avisos por e-mail e WhatsApp ficam na caixa de saída: falta plugar um provedor
  (implementar `dados::avisos::Enviador`) com as credenciais do escritório.
- O agente e a explicação pela IA foram testados com o mock do SDK; a latência e a
  qualidade com credencial real ainda não foram medidas.
- A imagem Docker não foi construída neste ambiente (sem Docker); o binário, o front-end e o
  script de backup foram testados separadamente.
