-- "Preparar o mês": cada execução confere todos os clientes em código e
-- transforma o que achou em propostas (acoes_propostas) para o contador aprovar.
CREATE TABLE preparos (
    id             INTEGER PRIMARY KEY,
    escritorio_id  INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    competencia    TEXT NOT NULL,
    origem         TEXT NOT NULL,          -- manual | automatico
    iniciado_por   TEXT,
    resultado      TEXT NOT NULL,          -- JSON: [{cliente_id, cliente, situacao, itens, propostas}]
    criado_em      TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_preparos_escritorio ON preparos(escritorio_id, id);
-- dia do mês em que o preparo roda sozinho (antes do fechamento automático)
ALTER TABLE configuracao_escritorio ADD COLUMN dia_preparo_auto INTEGER CHECK (dia_preparo_auto BETWEEN 1 AND 28);
