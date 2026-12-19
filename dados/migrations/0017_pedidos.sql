-- Pedidos de pendência ao cliente: o motor monta o rascunho com o que só o
-- cliente sabe responder (movimentos sem lançamento, lançamentos sem
-- categoria e sem sugestão); o escritório edita, aprova e envia pela caixa
-- de saída de avisos. O cliente responde pelo portal.
CREATE TABLE pedidos_pendencia (
    id            INTEGER PRIMARY KEY,
    cliente_id    INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    status        TEXT NOT NULL DEFAULT 'rascunho' CHECK (status IN ('rascunho', 'enviado', 'respondido', 'resolvido', 'cancelado')),
    assunto       TEXT NOT NULL,
    corpo         TEXT NOT NULL,
    itens         TEXT NOT NULL DEFAULT '[]',   -- JSON: [{tipo, ref_id, data, descricao, valor}]
    criado_por    INTEGER REFERENCES usuarios(id) ON DELETE SET NULL,
    criado_em     TEXT NOT NULL DEFAULT (datetime('now')),
    enviado_em    TEXT,
    avisos        INTEGER NOT NULL DEFAULT 0,
    resposta      TEXT,
    respondido_em TEXT,
    resolvido_em  TEXT
);
CREATE INDEX ix_pedidos_cliente ON pedidos_pendencia (cliente_id, id);
