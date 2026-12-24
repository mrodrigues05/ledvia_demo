-- Códigos de recuperação do segundo fator: 10 de uso único por usuário, gerados ao ativar o
-- aplicativo autenticador e mostrados uma vez. Guardamos só o hash (SHA-256 de "usuario:codigo").
CREATE TABLE codigos_recuperacao (
    id          INTEGER PRIMARY KEY,
    usuario_id  INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    hash        TEXT NOT NULL,
    usado_em    TEXT,
    criado_em   TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (usuario_id, hash)
);
