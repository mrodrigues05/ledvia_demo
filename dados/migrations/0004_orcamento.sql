-- FP&A: orçamento por cliente, competência e grupo da DRE.
-- Sem linhas para um mês, o FP&A usa uma referência automática
-- (média dos 3 meses anteriores) e diz isso na leitura.
CREATE TABLE orcamentos (
    id            INTEGER PRIMARY KEY,
    cliente_id    INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia   TEXT NOT NULL,                 -- AAAA-MM
    grupo_dre     TEXT NOT NULL,                 -- mesmo vocabulário de categorias.grupo_dre
    valor         REAL NOT NULL CHECK (valor >= 0),
    atualizado_em TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, competencia, grupo_dre)
);
CREATE INDEX idx_orcamentos_cliente ON orcamentos (cliente_id, competencia);
