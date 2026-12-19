-- A leitura e a classificação de planilhas pela IA também contam no uso
-- (antes, o CHECK recusava essas origens e o registro se perdia).
CREATE TABLE uso_ia_nova (
    id                INTEGER PRIMARY KEY,
    escritorio_id     INTEGER REFERENCES escritorios(id) ON DELETE CASCADE,
    cliente_id        INTEGER REFERENCES clientes(id) ON DELETE SET NULL,
    origem            TEXT NOT NULL CHECK (origem IN ('chat', 'fechamento', 'fechamento_correcao', 'leitura_planilha', 'classificacao_planilha')),
    modelo            TEXT NOT NULL,
    tokens_entrada    INTEGER NOT NULL DEFAULT 0,
    tokens_saida      INTEGER NOT NULL DEFAULT 0,
    tokens_cache_lido INTEGER NOT NULL DEFAULT 0,
    tokens_cache_gravado INTEGER NOT NULL DEFAULT 0,
    criado_em         TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT INTO uso_ia_nova SELECT * FROM uso_ia;
DROP TABLE uso_ia;
ALTER TABLE uso_ia_nova RENAME TO uso_ia;
CREATE INDEX ix_uso_ia_escritorio ON uso_ia (escritorio_id, criado_em);
