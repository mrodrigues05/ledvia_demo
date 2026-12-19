# Ledvia — v0

Analista contábil de IA para escritórios de contabilidade: junta os dados de cada cliente
(**qualquer fonte**: ERPs, planilhas, extrato bancário, XML de NF-e), organiza numa base SQL
em camadas, responde perguntas em português com um **agente** que consulta os dados (cada
passo visível, com o SQL usado), gera o **fechamento mensal explicado** de cada cliente e a
**leitura de FP&A** (orçado × realizado, projeção de 3 meses, indicadores e achados).

Como funciona, em PDF: [`docs/Ledvia-como-funciona.pdf`](docs/Ledvia-como-funciona.pdf)

Estratégia de produto: [`docs/ESTRATEGIA.md`](docs/ESTRATEGIA.md) · Contrato da API: [`docs/contrato-api.md`](docs/contrato-api.md) · Marca e design system: [`docs/MARCA.md`](docs/MARCA.md)

## Estrutura

```
contabil-ia/
├── dados/      camada de dados (crate Rust `dados`)
│   ├── migrations/   schema em 3 camadas: bruto → padronizado → analítico (views)
│   ├── src/fontes/   plugins de fonte: planilha, ofx, nfe_xml, omie, conta_azul, bling
│   ├── src/pipeline.rs  ingestão: extrai → grava bruto (versionado) → normaliza → upsert → concilia
│   ├── src/metricas.rs  métricas determinísticas (DRE, caixa, vencidos, qualidade)
│   ├── src/fpa.rs       FP&A: orçado × realizado, projeção, indicadores, achados
│   └── exemplos/     arquivos de exemplo (CSV, OFX, NF-e)
├── backend/    API HTTP + agente de IA (crate Rust `backend`, axum)
│   └── src/ia/       loop do agente, ferramentas, guarda de SQL (somente leitura + isolamento por cliente)
├── frontend/   React + TypeScript (Vite): Painel, Assistente, Fechamento, FP&A, Fontes de dados
├── docs/       estratégia, contrato da API, manual de marca e o PDF "como funciona" (fonte em docs/documento/)
└── design/     exploração visual e telas de referência
```

### Camadas de dados

| Camada | Tabelas | Para quê |
|---|---|---|
| Bruto | `fontes`, `ingestoes`, `registros_brutos` | Payload original de cada fonte, versionado por hash. Auditoria e reprocessamento sem chamar a fonte de novo |
| Padronizado | `lancamentos`, `movimentos_bancarios`, `notas_fiscais`, `categorias`, `contas_bancarias`, `contrapartes` | Modelo contábil único, com linhagem (`bruto_id`) até o registro de origem |
| Analítico | `vw_lancamentos`, `vw_dre_mensal`, `vw_fluxo_caixa_mensal`, `vw_titulos_abertos` | O que o agente e o fechamento consultam |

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

Abra http://localhost:5173 e clique em **Carregar dados de demonstração**: são 3 empresas
com 12 meses de dados ingeridos pelo pipeline real.

**Um binário só:** depois de `cd frontend && npm run build`, o `cargo run -p backend` também
serve o front-end em http://localhost:8080.

### Variáveis de ambiente

| Variável | Padrão | Descrição |
|---|---|---|
| `DATABASE_URL` | `sqlite://contabil.db?mode=rwc` | Banco SQLite |
| `PORT` | `8080` | Porta HTTP |
| `MODELO_IA` | `claude-opus-5-5` | Modelo do agente e do fechamento |
| `ANTHROPIC_API_KEY` | — | Ou um perfil do `ant auth login` |
| `CHAVE_CREDENCIAIS` | gerada em `.chave_credenciais` em dev | Chave (base64, 32 bytes) que cifra as credenciais dos ERPs. **Obrigatória em produção** |

## Testes

```bash
cargo test --workspace
cd frontend && npm test && npm run build
```

## Desempenho (medido: binário release, SQLite, requisições em sequência)

| Volume por cliente | Painel | FP&A | Fechamento (regras) |
|---|---|---|---|
| Demo (~400 lançamentos) | 2,8 ms | 5,3 ms | 6,3 ms |
| 100 mil lançamentos | 125 ms | 171 ms | 75 ms |
| 1 milhão de lançamentos | 1,5 s | 2,0 s | 0,84 s |

Mediana (p50). Scripts de carga e medição descritos no PDF. A resposta do chat depende do
modelo de IA e não está nesta tabela.

## Limitações conhecidas da v0

- O mapeamento de campos de Omie, Conta Azul e Bling segue a documentação pública e precisa
  ser validado com contas reais.
- SQLite e valores monetários em ponto flutuante arredondados a 2 casas. Em produção:
  Postgres com `NUMERIC`.
- Sem login, multiusuário ou multiescritório.
- O agente e a explicação do fechamento pela IA foram testados com o mock do SDK; falta uma
  rodada com credencial real e um conjunto de perguntas de avaliação (eval).
