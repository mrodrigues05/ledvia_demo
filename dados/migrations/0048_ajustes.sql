-- Ajustes de fechamento propostos pelo agente e aprovados pelo escritório.
-- Conta bancária definida pelo escritório: a próxima sincronização não a desfaz.
ALTER TABLE lancamentos ADD COLUMN conta_manual INTEGER NOT NULL DEFAULT 0;

CREATE TABLE ajustes_contabeis (
    id            INTEGER PRIMARY KEY,
    cliente_id    INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia   TEXT NOT NULL,                 -- AAAA-MM
    especie       TEXT NOT NULL,                 -- lancar_movimento | conciliar | definir_conta | provisionar | estornar_provisao
    descricao     TEXT NOT NULL,                 -- o resumo aprovado
    centavos      INTEGER NOT NULL DEFAULT 0,    -- efeito no resultado do mês (+ aumenta, − reduz)
    lancamento_id INTEGER REFERENCES lancamentos(id) ON DELETE SET NULL,
    movimento_id  INTEGER REFERENCES movimentos_bancarios(id) ON DELETE SET NULL,
    desfazer      TEXT NOT NULL DEFAULT '{}',    -- JSON: o que o desfazer precisa
    proposta_id   INTEGER REFERENCES acoes_propostas(id) ON DELETE SET NULL,
    aprovado_por  TEXT NOT NULL,
    aprovado_em   TEXT NOT NULL DEFAULT (datetime('now')),
    desfeito_por  TEXT,
    desfeito_em   TEXT
);
CREATE INDEX ix_ajustes_cliente ON ajustes_contabeis(cliente_id, competencia);
