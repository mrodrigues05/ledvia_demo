-- Decisão do escritório sobre cada oportunidade encontrada pelo motor.
-- Uma linha por cliente e oportunidade (chave): a decisão mais recente vale
-- enquanto a oportunidade continuar aparecendo; "reabrir" apaga a linha.
CREATE TABLE oportunidades_decisoes (
    id             INTEGER PRIMARY KEY,
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    chave          TEXT NOT NULL,
    competencia    TEXT NOT NULL,                 -- mês em que foi decidida
    decisao        TEXT NOT NULL CHECK (decisao IN ('aceita', 'descartada')),
    natureza       TEXT NOT NULL,
    valor_centavos INTEGER NOT NULL,              -- valor no momento da decisão
    decidida_por   TEXT,
    decidida_em    TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, chave)
);
CREATE INDEX ix_oport_decidida_em ON oportunidades_decisoes(decidida_em);
