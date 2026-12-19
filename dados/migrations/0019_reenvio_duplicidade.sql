-- Planilhas lidas com IA: a fonte é a ESTRUTURA do arquivo (impressão digital
-- dos cabeçalhos), não o nome. O mesmo relatório renomeado cai na mesma fonte.
ALTER TABLE fontes ADD COLUMN chave_estrutura TEXT;
CREATE INDEX ix_fontes_estrutura ON fontes (cliente_id, tipo, chave_estrutura);

-- Duplicidade ENTRE fontes (ex.: a mesma venda na planilha e no ERP). O
-- contador decide: "ignorar" um dos lados (fica fora da DRE, como cancelado,
-- e continua assim nas próximas ingestões) ou "manter" os dois (não são o mesmo).
CREATE TABLE duplicidades (
    id              INTEGER PRIMARY KEY,
    cliente_id      INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    lancamento_id   INTEGER NOT NULL REFERENCES lancamentos(id) ON DELETE CASCADE, -- ignorado (ou um dos dois, se "manter")
    outro_id        INTEGER NOT NULL REFERENCES lancamentos(id) ON DELETE CASCADE,
    decisao         TEXT NOT NULL CHECK (decisao IN ('ignorar', 'manter')),
    status_anterior TEXT,
    decidido_por    TEXT,
    decidido_em     TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (lancamento_id, outro_id)
);
CREATE INDEX ix_duplicidades_cliente ON duplicidades (cliente_id);
CREATE INDEX ix_lanc_cliente_tipo_valor ON lancamentos (cliente_id, tipo, valor);
