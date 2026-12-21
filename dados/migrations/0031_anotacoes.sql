-- Memória do escritório: o que o contador anotou sobre o mês de um cliente.
-- `conta` = categoria (nome) a que a anotação se refere; '' = o mês todo.
-- `nao_recorrente` = o evento não deve se repetir: o motor mostra o resultado
-- sem ele. As anotações voltam nos meses seguintes e vão para a IA como contexto.
CREATE TABLE anotacoes (
    id             INTEGER PRIMARY KEY,
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia    TEXT NOT NULL,
    conta          TEXT NOT NULL DEFAULT '',
    texto          TEXT NOT NULL,
    nao_recorrente INTEGER NOT NULL DEFAULT 0,
    autor          TEXT NOT NULL,
    criada_em      TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, competencia, conta)
);
CREATE INDEX ix_anotacoes_conta ON anotacoes(cliente_id, conta, competencia);
