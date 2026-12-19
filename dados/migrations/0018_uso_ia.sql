-- Uso da IA por chamada (tokens), para custo e para medir quantas vezes o
-- verificador pediu correção ao modelo.
CREATE TABLE uso_ia (
    id                INTEGER PRIMARY KEY,
    escritorio_id     INTEGER REFERENCES escritorios(id) ON DELETE CASCADE,
    cliente_id        INTEGER REFERENCES clientes(id) ON DELETE SET NULL,
    origem            TEXT NOT NULL CHECK (origem IN ('chat', 'fechamento', 'fechamento_correcao')),
    modelo            TEXT NOT NULL,
    tokens_entrada    INTEGER NOT NULL DEFAULT 0,
    tokens_saida      INTEGER NOT NULL DEFAULT 0,
    tokens_cache_lido INTEGER NOT NULL DEFAULT 0,
    tokens_cache_gravado INTEGER NOT NULL DEFAULT 0,
    criado_em         TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_uso_ia_escritorio ON uso_ia (escritorio_id, criado_em);
