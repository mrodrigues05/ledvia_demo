-- Exportação dos lançamentos para o Domínio: o de-para das contas (uma vez por cliente) e o
-- registro de cada arquivo gerado, para avisar antes de importar o mesmo mês duas vezes.
CREATE TABLE dominio_contas (
    cliente_id    INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    conta         TEXT NOT NULL,             -- código da conta na Ledvia (ex.: 4.2.003)
    nome          TEXT NOT NULL,             -- nome da conta quando o de-para foi feito: se mudar, o de-para não vale
    codigo        TEXT NOT NULL,             -- código reduzido no plano do Domínio (só dígitos)
    atualizado_por TEXT,
    atualizado_em TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (cliente_id, conta)
);

CREATE TABLE exportacoes_contabeis (
    id             INTEGER PRIMARY KEY,
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    destino        TEXT NOT NULL DEFAULT 'dominio',
    competencia    TEXT NOT NULL,
    lotes          INTEGER NOT NULL,
    total_centavos INTEGER NOT NULL,
    sha256         TEXT NOT NULL,
    gerado_por     TEXT,
    gerado_em      TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_exportacoes_cliente ON exportacoes_contabeis (cliente_id, competencia);
