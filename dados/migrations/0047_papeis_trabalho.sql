-- Papéis de trabalho: a conciliação de cada conta patrimonial no fim do mês.
-- O saldo contábil vem do balancete (código); aqui fica só o que é decisão
-- ou evidência da equipe: o saldo do documento quando não há suporte
-- automático, os itens que explicam a diferença e as assinaturas.
CREATE TABLE papeis_trabalho (
    id                  INTEGER PRIMARY KEY,
    cliente_id          INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia         TEXT NOT NULL,               -- AAAA-MM
    conta               TEXT NOT NULL,               -- código contábil (1.1.2.01)
    suporte_centavos    INTEGER,                     -- saldo do documento, informado (NULL = sem ou automático)
    fonte_suporte       TEXT,                        -- "extrato Banco X de 30/11", "contagem de caixa"
    nota                TEXT,
    preparado_por       TEXT,
    preparado_em        TEXT,
    revisado_por        TEXT,
    revisado_em         TEXT,
    -- o que estava na tela na assinatura: mudou depois, o papel fica desatualizado
    assinado_contabil   INTEGER,
    assinado_suporte    INTEGER,
    assinado_itens      INTEGER,
    UNIQUE (cliente_id, competencia, conta)
);

CREATE TABLE papeis_itens (
    id          INTEGER PRIMARY KEY,
    papel_id    INTEGER NOT NULL REFERENCES papeis_trabalho(id) ON DELETE CASCADE,
    descricao   TEXT NOT NULL,
    centavos    INTEGER NOT NULL,                    -- + o livro tem a mais que o documento
    criado_por  TEXT NOT NULL,
    criado_em   TEXT NOT NULL
);
CREATE INDEX ix_papeis_itens_papel ON papeis_itens(papel_id);

-- aging de Clientes e Fornecedores: só os títulos em aberto (os pagos depois do
-- fim do mês saem do índice de pagamento)
CREATE INDEX ix_lanc_abertos_tipo ON lancamentos(cliente_id, tipo, data_competencia) WHERE status = 'aberto';
