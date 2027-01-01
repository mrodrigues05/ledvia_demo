-- L5: extrato por e-mail encaminhado. Cada cliente tem um endereço de recebimento próprio,
-- extrato+<token>@<domínio>; o token (aleatório, longo) é a parte do endereço que diz de quem é,
-- e o escritório troca quando quiser (o antigo para de receber na hora).
CREATE TABLE email_entrada_enderecos (
    cliente_id INTEGER PRIMARY KEY REFERENCES clientes(id) ON DELETE CASCADE,
    token      TEXT NOT NULL UNIQUE,
    criado_em  TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Remetentes que o escritório aprovou para o cliente (a equipe do escritório e o acesso do
-- próprio cliente já são conhecidos). Remetente desconhecido não importa nada sozinho.
CREATE TABLE email_entrada_remetentes (
    id           INTEGER PRIMARY KEY,
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    email        TEXT NOT NULL COLLATE NOCASE,
    aprovado_por TEXT,
    criado_em    TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, email)
);

-- Cada mensagem recebida e o que aconteceu com cada anexo (JSON: nome, tipo, tamanho, sha256,
-- arquivo guardado, situação, motivo e a leitura que ele gerou).
CREATE TABLE email_entrada_mensagens (
    id           INTEGER PRIMARY KEY,
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    remetente    TEXT,
    assunto      TEXT,
    message_id   TEXT,
    situacao     TEXT NOT NULL CHECK (situacao IN ('importada', 'quarentena', 'aprovada', 'recusada', 'sem_anexo')),
    motivo       TEXT,
    anexos       TEXT NOT NULL DEFAULT '[]',
    recebida_em  TEXT NOT NULL DEFAULT (datetime('now')),
    decidida_por TEXT,
    decidida_em  TEXT
);
-- o provedor reenvia a mesma mensagem quando não recebe resposta: o Message-ID não entra duas vezes
CREATE UNIQUE INDEX ux_email_mensagem ON email_entrada_mensagens (cliente_id, message_id) WHERE message_id IS NOT NULL;
CREATE INDEX ix_email_mensagens_cliente ON email_entrada_mensagens (cliente_id, id);
