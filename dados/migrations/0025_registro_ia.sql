-- Registro de cada chamada da IA: além dos tokens, quanto demorou, por que
-- parou, quais ferramentas pediu, a que se refere (conversa, importação,
-- fechamento...) e o erro, se houve. As origens passam a ser validadas no
-- código (novos agentes não precisam de migração para registrar uso).
CREATE TABLE uso_ia_nova (
    id                INTEGER PRIMARY KEY,
    escritorio_id     INTEGER REFERENCES escritorios(id) ON DELETE CASCADE,
    cliente_id        INTEGER REFERENCES clientes(id) ON DELETE SET NULL,
    origem            TEXT NOT NULL,
    modelo            TEXT NOT NULL,
    tokens_entrada    INTEGER NOT NULL DEFAULT 0,
    tokens_saida      INTEGER NOT NULL DEFAULT 0,
    tokens_cache_lido INTEGER NOT NULL DEFAULT 0,
    tokens_cache_gravado INTEGER NOT NULL DEFAULT 0,
    criado_em         TEXT NOT NULL DEFAULT (datetime('now')),
    duracao_ms        INTEGER,
    parada            TEXT,
    ferramentas       TEXT,
    referencia        TEXT,
    erro              TEXT
);
INSERT INTO uso_ia_nova (id, escritorio_id, cliente_id, origem, modelo, tokens_entrada, tokens_saida, tokens_cache_lido, tokens_cache_gravado, criado_em)
    SELECT id, escritorio_id, cliente_id, origem, modelo, tokens_entrada, tokens_saida, tokens_cache_lido, tokens_cache_gravado, criado_em FROM uso_ia;
DROP TABLE uso_ia;
ALTER TABLE uso_ia_nova RENAME TO uso_ia;
CREATE INDEX ix_uso_ia_escritorio ON uso_ia (escritorio_id, criado_em);
CREATE INDEX ix_uso_ia_referencia ON uso_ia (referencia);
