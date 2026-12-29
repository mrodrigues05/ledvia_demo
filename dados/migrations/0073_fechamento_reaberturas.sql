-- Mês aprovado e reaberto: guarda o que estava aprovado, para a nova aprovação dizer o que mudou
-- ("corrigido em 10/12: de R$ X para R$ Y") ao escritório e ao cliente.
CREATE TABLE fechamento_reaberturas (
    id INTEGER PRIMARY KEY,
    cliente_id INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia TEXT NOT NULL,
    resultado REAL NOT NULL,
    aprovado_por TEXT,
    aprovado_em TEXT,
    nota_revisao TEXT,
    reaberto_em TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_fechamento_reaberturas ON fechamento_reaberturas(cliente_id, competencia, id);
