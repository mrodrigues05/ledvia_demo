-- O escritório devolve ao cliente um item que veio com resposta errada: o item volta a
-- ficar sem resposta no link (só valem as respostas depois da devolução) e a nota aparece lá.
CREATE TABLE pedido_devolucoes (
    id           INTEGER PRIMARY KEY,
    pedido_id    INTEGER NOT NULL REFERENCES pedidos_pendencia(id) ON DELETE CASCADE,
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    tipo         TEXT NOT NULL,
    ref_id       INTEGER NOT NULL,
    nota         TEXT NOT NULL,
    -- maior id de pedido_respostas no momento: respostas até ele não contam mais para o item
    ate_resposta INTEGER NOT NULL DEFAULT 0,
    usuario      TEXT,
    criada_em    TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_pedido_devolucoes ON pedido_devolucoes (pedido_id, tipo, ref_id);
