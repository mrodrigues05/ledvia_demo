-- Caixa de saída de avisos ao cliente final (padrão outbox). Quem gera o aviso
-- só grava aqui; um enviador (e-mail, WhatsApp) consome as pendentes. Sem
-- enviador configurado, os avisos ficam pendentes e visíveis ao escritório.
CREATE TABLE avisos (
    id          INTEGER PRIMARY KEY,
    cliente_id  INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    usuario_id  INTEGER REFERENCES usuarios(id) ON DELETE SET NULL,
    canal       TEXT NOT NULL CHECK (canal IN ('email', 'whatsapp')),
    destino     TEXT NOT NULL,
    assunto     TEXT NOT NULL,
    corpo       TEXT NOT NULL,
    status      TEXT NOT NULL DEFAULT 'pendente' CHECK (status IN ('pendente', 'enviado', 'falhou')),
    criado_em   TEXT NOT NULL DEFAULT (datetime('now')),
    enviado_em  TEXT,
    erro        TEXT
);
CREATE INDEX ix_avisos_cliente ON avisos (cliente_id, criado_em);
CREATE INDEX ix_avisos_pendentes ON avisos (status) WHERE status = 'pendente';
