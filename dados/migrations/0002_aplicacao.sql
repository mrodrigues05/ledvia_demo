-- =====================================================================
-- Contábil IA — tabelas da aplicação (fora das camadas de dados)
-- =====================================================================

-- Fechamento mensal explicado: métricas calculadas de forma determinística
-- em SQL + explicação (IA ou regras). Um por cliente e competência; gerar de
-- novo substitui o anterior.
CREATE TABLE fechamentos (
    id           INTEGER PRIMARY KEY,
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia  TEXT NOT NULL,             -- AAAA-MM
    gerado_por   TEXT NOT NULL,             -- id do modelo de IA ou 'regras'
    gerado_em    TEXT NOT NULL DEFAULT (datetime('now')),
    metricas     TEXT NOT NULL,             -- JSON
    explicacao   TEXT NOT NULL,             -- JSON
    UNIQUE (cliente_id, competencia)
);

-- Auditoria do assistente: cada pergunta feita ao agente...
CREATE TABLE conversas (
    id            INTEGER PRIMARY KEY,
    cliente_id    INTEGER REFERENCES clientes(id) ON DELETE CASCADE, -- NULL = escritório todo
    pergunta      TEXT NOT NULL,
    resposta      TEXT,
    erro          TEXT,
    modelo        TEXT,
    iniciada_em   TEXT NOT NULL DEFAULT (datetime('now')),
    finalizada_em TEXT
);

-- ...e cada ferramenta que ele usou, inclusive o SQL efetivamente executado.
CREATE TABLE perguntas (
    id           INTEGER PRIMARY KEY,
    conversa_id  INTEGER NOT NULL REFERENCES conversas(id) ON DELETE CASCADE,
    ferramenta   TEXT NOT NULL,
    entrada      TEXT NOT NULL,             -- JSON enviado pelo modelo
    sql_executado TEXT,                     -- SQL após validação e escopo por cliente
    resumo       TEXT,
    erro         TEXT,
    criada_em    TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_perguntas_conversa ON perguntas(conversa_id);

-- Conciliação bancária: busca rápida de lançamentos já conciliados.
CREATE INDEX ix_mov_lancamento ON movimentos_bancarios(lancamento_id);
