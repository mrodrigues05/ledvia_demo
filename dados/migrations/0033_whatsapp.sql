-- Pedidos de pendência pelo WhatsApp.
-- `clientes.whatsapp`: número do contato da empresa (só dígitos, com 55 e DDD).
-- Cada pedido enviado ganha um link de resposta sem login: o hash serve para
-- achar o pedido; a versão cifrada (cofre) permite mostrar o link de novo ao
-- escritório. O link vale até o pedido ser encerrado ou expirar.
ALTER TABLE clientes ADD COLUMN whatsapp TEXT;
ALTER TABLE pedidos_pendencia ADD COLUMN link_hash TEXT;
ALTER TABLE pedidos_pendencia ADD COLUMN link_cifrado TEXT;
ALTER TABLE pedidos_pendencia ADD COLUMN link_expira TEXT;
ALTER TABLE pedidos_pendencia ADD COLUMN lembretes INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pedidos_pendencia ADD COLUMN lembrado_em TEXT;
CREATE UNIQUE INDEX ux_pedidos_link ON pedidos_pendencia (link_hash) WHERE link_hash IS NOT NULL;

-- Resposta item a item (pelo link, pelo portal ou pelo WhatsApp). `ref_id`
-- nulo = resposta geral (mensagem de WhatsApp sem item). Anexo opcional
-- (foto ou PDF do comprovante).
CREATE TABLE pedido_respostas (
    id          INTEGER PRIMARY KEY,
    pedido_id   INTEGER NOT NULL REFERENCES pedidos_pendencia(id) ON DELETE CASCADE,
    cliente_id  INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    tipo        TEXT,
    ref_id      INTEGER,
    texto       TEXT NOT NULL DEFAULT '',
    anexo_nome  TEXT,
    anexo_tipo  TEXT,
    anexo_bytes BLOB,
    canal       TEXT NOT NULL CHECK (canal IN ('link', 'portal', 'whatsapp')),
    origem_id   TEXT UNIQUE,              -- id da mensagem no WhatsApp (não grava duas vezes)
    criada_em   TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_pedido_respostas ON pedido_respostas (pedido_id, tipo, ref_id);
