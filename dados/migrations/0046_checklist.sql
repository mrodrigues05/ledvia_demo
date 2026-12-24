-- Checklist de fechamento: o modelo do escritório (itens padrão, com prazo em
-- dia útil do mês seguinte) e os itens de cada cliente × competência.
-- Itens automáticos (`automatica` preenchida) têm a situação calculada em
-- código a cada leitura; o que se grava neles é só a decisão humana
-- (não se aplica, ou aceito com ressalva), sempre com nota.
CREATE TABLE checklist_modelo (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    titulo        TEXT NOT NULL,
    descricao     TEXT,
    automatica    TEXT,                       -- chave da conferência automática; NULL = item manual
    dia_util      INTEGER NOT NULL DEFAULT 5 CHECK (dia_util BETWEEN 1 AND 22),
    ordem         INTEGER NOT NULL DEFAULT 0,
    ativo         INTEGER NOT NULL DEFAULT 1,
    criado_em     TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_checklist_modelo ON checklist_modelo (escritorio_id, ordem);
CREATE UNIQUE INDEX ux_checklist_modelo_auto ON checklist_modelo (escritorio_id, automatica) WHERE automatica IS NOT NULL;

CREATE TABLE checklist_itens (
    id             INTEGER PRIMARY KEY,
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia    TEXT NOT NULL,             -- AAAA-MM
    modelo_id      INTEGER REFERENCES checklist_modelo(id) ON DELETE SET NULL,  -- NULL = item avulso deste mês
    titulo         TEXT NOT NULL,
    descricao      TEXT,
    automatica     TEXT,
    prazo          TEXT NOT NULL,             -- AAAA-MM-DD
    ordem          INTEGER NOT NULL DEFAULT 0,
    responsavel_id INTEGER REFERENCES usuarios(id) ON DELETE SET NULL,
    status         TEXT NOT NULL DEFAULT 'pendente' CHECK (status IN ('pendente', 'feito', 'nao_se_aplica')),
    concluido_por  TEXT,
    concluido_em   TEXT,
    nota           TEXT,
    criado_em      TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE UNIQUE INDEX ux_checklist_item_modelo ON checklist_itens (cliente_id, competencia, modelo_id) WHERE modelo_id IS NOT NULL;
CREATE INDEX ix_checklist_itens ON checklist_itens (cliente_id, competencia);
