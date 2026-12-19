-- Vários escritórios na mesma instalação, login com papéis e trilha de auditoria.

CREATE TABLE escritorios (
    id        INTEGER PRIMARY KEY,
    nome      TEXT NOT NULL,
    criado_em TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Cada cliente pertence a um escritório. NULL só em bases antigas, até a configuração inicial.
ALTER TABLE clientes ADD COLUMN escritorio_id INTEGER REFERENCES escritorios(id) ON DELETE CASCADE;
CREATE INDEX ix_clientes_escritorio ON clientes(escritorio_id);

CREATE TABLE usuarios (
    id                INTEGER PRIMARY KEY,
    escritorio_id     INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    nome              TEXT NOT NULL,
    email             TEXT NOT NULL UNIQUE COLLATE NOCASE,
    senha_hash        TEXT NOT NULL,                 -- argon2id
    papel             TEXT NOT NULL CHECK (papel IN ('socio', 'analista', 'cliente')),
    cliente_id        INTEGER REFERENCES clientes(id) ON DELETE CASCADE, -- obrigatório para papel 'cliente'
    ativo             INTEGER NOT NULL DEFAULT 1,
    falhas_login      INTEGER NOT NULL DEFAULT 0,
    bloqueado_ate     TEXT,
    criado_em         TEXT NOT NULL DEFAULT (datetime('now')),
    CHECK ((papel = 'cliente') = (cliente_id IS NOT NULL))
);

-- Guardamos só o hash do token de sessão.
CREATE TABLE sessoes (
    token_hash TEXT PRIMARY KEY,
    usuario_id INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    criada_em  TEXT NOT NULL DEFAULT (datetime('now')),
    expira_em  TEXT NOT NULL
);
CREATE INDEX ix_sessoes_usuario ON sessoes(usuario_id);

-- Quem fez o quê: toda alteração, exportação e pergunta ao assistente.
CREATE TABLE auditoria (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER REFERENCES escritorios(id) ON DELETE CASCADE,
    usuario_id    INTEGER REFERENCES usuarios(id) ON DELETE SET NULL,
    usuario_email TEXT,
    metodo        TEXT NOT NULL,
    caminho       TEXT NOT NULL,
    cliente_id    INTEGER,          -- sem FK: o registro sobrevive à exclusão do cliente (LGPD)
    status        INTEGER NOT NULL,
    em            TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_auditoria_escritorio ON auditoria(escritorio_id, em);
