-- Higiene dos dados: categoria definida pelo escritório (a ingestão não
-- sobrescreve) e pares de conciliação recusados (a conciliação automática
-- não volta a ligar o mesmo par).
ALTER TABLE lancamentos ADD COLUMN categoria_manual INTEGER NOT NULL DEFAULT 0;

CREATE TABLE conciliacoes_rejeitadas (
    movimento_id  INTEGER NOT NULL REFERENCES movimentos_bancarios(id) ON DELETE CASCADE,
    lancamento_id INTEGER NOT NULL REFERENCES lancamentos(id) ON DELETE CASCADE,
    em            TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (movimento_id, lancamento_id)
) WITHOUT ROWID;

CREATE INDEX ix_lanc_sem_categoria ON lancamentos (cliente_id) WHERE categoria_id IS NULL AND status <> 'cancelado';
CREATE INDEX ix_mov_nao_conciliado ON movimentos_bancarios (cliente_id) WHERE lancamento_id IS NULL;
