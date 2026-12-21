-- Chaves de acesso pessoais (servidor MCP: Claude Code e outros assistentes
-- consultam a carteira com as ferramentas do motor). Só o hash é guardado;
-- a chave aparece uma vez, na criação. Cada chave age como o usuário dono,
-- com o mesmo escopo (escritório todo ou só a empresa do acesso de cliente).
CREATE TABLE tokens_api (
    id          INTEGER PRIMARY KEY,
    usuario_id  INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    nome        TEXT NOT NULL,
    token_hash  TEXT NOT NULL UNIQUE,
    prefixo     TEXT NOT NULL,
    criado_em   TEXT NOT NULL DEFAULT (datetime('now')),
    ultimo_uso  TEXT,
    revogado_em TEXT
);
CREATE INDEX ix_tokens_api_usuario ON tokens_api(usuario_id);
