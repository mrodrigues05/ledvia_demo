-- Calendário de obrigações e entrega de guias (demanda L2).
-- O calendário sai do código (`motor::obrigacoes`); aqui fica só o que é fato:
-- o perfil que muda as obrigações (folha, parcelamento) e cada guia enviada,
-- com quem enviou, quando o cliente abriu no portal e, se informado, quando pagou.
ALTER TABLE clientes ADD COLUMN tem_folha INTEGER NOT NULL DEFAULT 0;
ALTER TABLE clientes ADD COLUMN tem_parcelamento INTEGER NOT NULL DEFAULT 0;

CREATE TABLE guias (
    id             INTEGER PRIMARY KEY,
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    obrigacao      TEXT NOT NULL,              -- chave de motor::obrigacoes (das, dctfweb, fgts...)
    competencia    TEXT NOT NULL,              -- AAAA-MM, AAAA-Tn ou AAAA
    vencimento     TEXT NOT NULL,              -- AAAA-MM-DD (o do calendário, ou o da guia)
    responsavel_id INTEGER REFERENCES usuarios(id) ON DELETE SET NULL,
    valor_centavos INTEGER,                    -- o valor da guia, digitado pelo escritório
    arquivo_nome   TEXT,
    arquivo_tipo   TEXT,
    arquivo        BLOB,                       -- o PDF da guia (NULL = ainda não enviada)
    enviada_em     TEXT,
    enviada_por    TEXT,
    aberta_em      TEXT,                       -- a primeira vez que o cliente abriu no portal
    aberturas      INTEGER NOT NULL DEFAULT 0,
    paga_em        TEXT,
    criado_em      TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, obrigacao, competencia)
);
CREATE INDEX ix_guias_vencimento ON guias (vencimento);
