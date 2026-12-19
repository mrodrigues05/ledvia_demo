-- Contas: recuperar senha, convite por e-mail e segundo fator (TOTP).

-- Tokens de uso único. Guardamos só o hash, como nas sessões.
CREATE TABLE tokens_conta (
    token_hash  TEXT PRIMARY KEY,
    usuario_id  INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    finalidade  TEXT NOT NULL CHECK (finalidade IN ('redefinir', 'convite')),
    criado_em   TEXT NOT NULL DEFAULT (datetime('now')),
    expira_em   TEXT NOT NULL,
    usado_em    TEXT
);
CREATE INDEX ix_tokens_conta_usuario ON tokens_conta (usuario_id, criado_em);

-- Caixa de saída dos e-mails do sistema (conta e operação), separada dos
-- avisos ao cliente. Depois do envio, o link de uso único é apagado do corpo.
CREATE TABLE emails_sistema (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER REFERENCES escritorios(id) ON DELETE CASCADE,
    usuario_id    INTEGER REFERENCES usuarios(id) ON DELETE SET NULL,
    tipo          TEXT NOT NULL CHECK (tipo IN ('redefinir_senha', 'convite', 'alerta_operacao')),
    destino       TEXT NOT NULL,
    assunto       TEXT NOT NULL,
    corpo         TEXT NOT NULL,
    status        TEXT NOT NULL DEFAULT 'pendente' CHECK (status IN ('pendente', 'enviado', 'falhou')),
    tentativas    INTEGER NOT NULL DEFAULT 0,
    criado_em     TEXT NOT NULL DEFAULT (datetime('now')),
    enviado_em    TEXT,
    erro          TEXT
);
CREATE INDEX ix_emails_sistema_pendentes ON emails_sistema (status) WHERE status = 'pendente';

-- Segundo fator: segredo TOTP cifrado com a chave do cofre; ultimo_passo
-- impede reusar o mesmo código (janela de 30 s).
ALTER TABLE usuarios ADD COLUMN totp_segredo TEXT;
ALTER TABLE usuarios ADD COLUMN totp_ativo INTEGER NOT NULL DEFAULT 0;
ALTER TABLE usuarios ADD COLUMN totp_ultimo_passo INTEGER;
