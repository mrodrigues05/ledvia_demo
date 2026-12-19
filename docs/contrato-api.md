# Contrato da API — v0

Back-end Rust (axum) em `http://localhost:8080`. Front-end Vite em `http://localhost:5173`
com proxy `/api` → `:8080`. Todo JSON em UTF-8; datas `AAAA-MM-DD`; competência `AAAA-MM`;
valores monetários em número (reais, 2 casas). Percentuais (`margem`, `variacao_pct`,
`participacao`) são **frações** (0.12 = 12%); `variacao_pct` é `null` quando o mês anterior é zero. Erros: HTTP 4xx/5xx com `{"erro": "mensagem"}`.

## Saúde
`GET /api/saude` → `{"ok": true, "ia_configurada": bool, "modelo": "claude-opus-5-5"}`

## Clientes (empresas atendidas pelo escritório)
- `GET /api/clientes` → `[Cliente]`
- `POST /api/clientes` `{nome, cnpj?, regime_tributario?, segmento?}` → `Cliente`
- `POST /api/demo` → cria clientes de demonstração com 12 meses de dados ingeridos
  pelo pipeline real (planilha + extrato OFX + XML de NF-e) → `{"clientes": [Cliente]}`. Idempotente.

`Cliente = {id, nome, cnpj, regime_tributario, segmento}`

## Painel
`GET /api/clientes/:id/resumo?competencia=AAAA-MM` (padrão: último mês **fechado** com dados) →
```json
{
  "competencia": "2026-11",
  "receita": 0, "despesa": 0, "resultado": 0, "margem": 0.0,
  "caixa_entradas": 0, "caixa_saidas": 0,
  "a_receber_vencido": 0, "a_pagar_vencido": 0,
  "serie": [{"competencia": "2026-01", "receita": 0, "despesa": 0, "resultado": 0}],
  "qualidade": {"sem_categoria": 0, "movimentos_nao_conciliados": 0}
}
```

## Fontes de dados (camada de dados genérica)
- `GET /api/fontes/catalogo` → `[Plugin]`
  `Plugin = {tipo, nome, descricao, modo: "api"|"arquivo", campos_config: [{nome, rotulo, segredo: bool}], extensoes: [".csv", ...]}`
  Tipos v0: `planilha`, `ofx`, `nfe_xml` (arquivo); `omie`, `conta_azul`, `bling` (api).
- `GET /api/clientes/:id/fontes` → `[Fonte]` — `Fonte = {id, tipo, nome, status, ultima_ingestao}`
- `POST /api/clientes/:id/fontes` `{tipo, nome, config: {...}}` → `Fonte` (config é cifrada; nunca retorna)
- `POST /api/fontes/:id/sincronizar` `{de?, ate?}` → `Ingestao` (fontes do modo api)
- `POST /api/clientes/:id/arquivos` multipart (`arquivo`, opcional `tipo`; sem tipo, detecta pela extensão:
  .csv/.xlsx → planilha, .ofx → ofx, .xml → nfe_xml). Cria a fonte do arquivo se não existir → `Ingestao`
- `POST /api/fontes/:id/reprocessar` → `Ingestao` — refaz a camada padronizada a partir da última versão
  de cada registro bruto, sem chamar a fonte (útil quando um mapeamento muda)
- `GET /api/clientes/:id/ingestoes` → `[Ingestao]`

`Ingestao = {id, fonte_id, fonte_nome, fonte_tipo, status: "executando"|"sucesso"|"erro", descricao,
brutos_novos, brutos_iguais, padronizados: {"lancamentos": 10, ...}, avisos: [str], erro, iniciada_em}`

## Assistente (agente com ferramentas) — SSE
`POST /api/chat` `{"cliente_id": number|null, "mensagens": [{"role": "user"|"assistant", "content": "..."}]}`
Resposta `text/event-stream`. Eventos:
- `event: passo` `data: {"ferramenta": "consultar_sql", "entrada": {...}, "resumo": "12 linhas",
  "sql": "SELECT ...", "colunas": ["..."], "linhas": [[...]]}` — a cada ferramenta que o agente usa
  (`sql`, `colunas`, `linhas` só em consultas; no máximo 50 linhas)
- `event: resposta` `data: {"texto": "markdown em português"}`
- `event: erro` `data: {"mensagem": "..."}`
- `event: fim` `data: {}`

Sem `ANTHROPIC_API_KEY`/credencial: responde `event: erro` explicando como configurar.

## Fechamento mensal
- `POST /api/clientes/:id/fechamentos` `{"competencia": "2026-11"}` → `Fechamento`
- `GET /api/clientes/:id/fechamentos` → `[Fechamento]` (mês mais recente primeiro; um por cliente e mês —
  gerar de novo substitui)

```json
{
  "id": 1, "competencia": "2026-11", "gerado_por": "claude-opus-5-5" | "regras", "gerado_em": "...",
  "metricas": {
    "dre": [{"grupo": "receita_bruta", "rotulo": "Receita bruta", "valor": 0, "anterior": 0, "variacao_pct": 0.0}],
    "resultado": 0, "margem": 0.0,
    "caixa": {"entradas": 0, "saidas": 0, "saldo": 0},
    "a_receber_vencido": {"valor": 0, "qtd": 0}, "a_pagar_vencido": {"valor": 0, "qtd": 0},
    "maiores_despesas": [{"categoria": "...", "valor": 0, "anterior": 0, "variacao_pct": 0.0}],
    "concentracao_receita": [{"contraparte": "...", "valor": 0, "participacao": 0.0}],
    "notas_vs_receita": {"notas_saida": 0, "receita_lancada": 0, "diferenca": 0},
    "qualidade": {"sem_categoria": 0, "movimentos_nao_conciliados": 0, "duplicidades_suspeitas": 0}
  },
  "explicacao": {
    "resumo_executivo": "texto",
    "destaques": [{"titulo": "...", "explicacao": "..."}],
    "alertas": [{"severidade": "alta"|"media"|"baixa", "titulo": "...", "detalhe": "...", "acao_sugerida": "..."}],
    "perguntas_para_o_cliente": ["..."],
    "pendencias": ["..."]
  }
}
```

## FP&A (leitura rápida, orçado × realizado, projeção)
Tudo é calculado em SQL/Rust, de forma determinística; a IA só explica (ferramenta `analisar_fpa` do agente).

- `GET /api/clientes/:id/fpa?competencia=AAAA-MM` (padrão: último mês fechado) → `LeituraFpa`.
  400 se a competência for inválida, 404 se o cliente não existir.
- `PUT /api/clientes/:id/orcamento` `{"competencia": "2026-11", "linhas": [{"grupo": "receita_bruta", "valor": 450000}]}`
  → `LeituraFpa` já recalculada. Substitui o orçamento do mês inteiro. 400 para grupo desconhecido ou valor negativo.
  Sem orçamento salvo, a referência é a **média dos 3 meses anteriores** (`orcamento_origem: "referencia_automatica"`).

```json
{
  "competencia": "2026-11",
  "orcamento_origem": "manual" | "referencia_automatica",
  "orcado_vs_realizado": [{"grupo": "receita_bruta", "rotulo": "Receita bruta", "natureza": "receita" | "despesa",
    "orcado": 0, "realizado": 0, "desvio": 0, "desvio_pct": 0.0, "efeito": "favoravel" | "desfavoravel" | "neutro"}],
  "totais": {"receita_orcada": 0, "receita_realizada": 0, "despesa_orcada": 0, "despesa_realizada": 0,
    "resultado_orcado": 0, "resultado_realizado": 0, "desvio_resultado": 0},
  "projecao": [{"competencia": "2027-01", "projetado": true, "receita": 0, "despesa": 0, "resultado": 0,
    "faixa": 0, "caixa": 0}],
  "metodo_projecao": "texto",
  "indicadores": {"margem_bruta": 0.0, "margem_liquida": 0.0, "ponto_equilibrio": 0, "folga_equilibrio": 0.0,
    "prazo_recebimento_dias": 0, "prazo_pagamento_dias": 0, "crescimento_receita_3m": 0.0,
    "caixa": 0, "runway_meses": null},
  "resumo": "os 3 achados mais importantes, em texto",
  "insights": [{"tom": "critico" | "atencao" | "bom" | "neutro", "titulo": "...", "texto": "..."}],
  "calculado_em_ms": 4.4
}
```
