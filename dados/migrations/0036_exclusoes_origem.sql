-- Lançamentos que sumiram da fonte (excluídos no ERP). Não apagamos: o lançamento vira
-- 'cancelado' e fica aqui o registro, para mostrar, conferir e desfazer.
--   aplicada = 1   cancelado pela Ledvia
--   aplicada = 0   suspenso: sumiu coisa demais de uma vez (falha da API ou filtro
--                  diferente do esperado); nada foi alterado até alguém aplicar
--   voltou_em      o registro reapareceu na fonte (a sincronização o restaurou)
--   desfeita_em    alguém disse que não foi excluído; não é cancelado de novo
CREATE TABLE exclusoes_origem (
    id               INTEGER PRIMARY KEY,
    cliente_id       INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    fonte_id         INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    ingestao_id      INTEGER REFERENCES ingestoes(id) ON DELETE SET NULL,
    lancamento_id    INTEGER NOT NULL REFERENCES lancamentos(id) ON DELETE CASCADE,
    entidade         TEXT NOT NULL,
    id_externo       TEXT NOT NULL,
    status_anterior  TEXT NOT NULL,
    centavos         INTEGER NOT NULL,
    aplicada         INTEGER NOT NULL,
    criado_em        TEXT NOT NULL DEFAULT (datetime('now')),
    voltou_em        TEXT,
    desfeita_em      TEXT,
    desfeita_por     TEXT
);
CREATE INDEX ix_exclusoes_cliente ON exclusoes_origem (cliente_id, criado_em);
CREATE INDEX ix_exclusoes_lanc ON exclusoes_origem (lancamento_id);
