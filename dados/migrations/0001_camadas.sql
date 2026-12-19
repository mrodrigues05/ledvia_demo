-- =====================================================================
-- Contábil IA — camada de dados
--
-- Três camadas, como um pequeno data lakehouse dentro de um banco SQL:
--   1. BRUTO        registros_brutos: o payload original de qualquer fonte,
--                   versionado por hash. Auditável e reprocessável sem
--                   chamar a fonte de novo.
--   2. PADRONIZADO  modelo contábil único (lancamentos, movimentos_bancarios,
--                   notas_fiscais...), com linhagem até o registro bruto.
--   3. ANALÍTICO    views prontas para consumo (DRE, fluxo de caixa, aging),
--                   que é o que a IA e o fechamento consultam.
--
-- Convenções: valores monetários sempre POSITIVOS (o sentido vem de `tipo`);
-- datas em texto ISO 'AAAA-MM-DD'; competência mensal 'AAAA-MM'.
-- =====================================================================

-- ---------- cadastro ----------

CREATE TABLE clientes (
    id                INTEGER PRIMARY KEY,
    nome              TEXT NOT NULL,          -- razão social / nome fantasia
    cnpj              TEXT,                   -- só dígitos; usado p/ saber se NF é de entrada ou saída
    regime_tributario TEXT,                   -- simples_nacional | lucro_presumido | lucro_real | mei
    segmento          TEXT,
    criado_em         TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Uma fonte é qualquer origem de dados de um cliente: ERP via API, planilha,
-- extrato OFX, XMLs de NF-e... (`tipo` = id do plugin no catálogo).
CREATE TABLE fontes (
    id               INTEGER PRIMARY KEY,
    cliente_id       INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    tipo             TEXT NOT NULL,           -- omie | conta_azul | bling | planilha | ofx | nfe_xml | ...
    nome             TEXT NOT NULL,
    config_cifrada   TEXT,                    -- credenciais/config, cifradas (ChaCha20-Poly1305)
    status           TEXT NOT NULL DEFAULT 'ativa',  -- ativa | erro | desativada
    ultima_ingestao  TEXT,
    criado_em        TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_fontes_cliente ON fontes(cliente_id);

-- ---------- camada 1: BRUTO ----------

CREATE TABLE ingestoes (
    id             INTEGER PRIMARY KEY,
    fonte_id       INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    iniciada_em    TEXT NOT NULL DEFAULT (datetime('now')),
    finalizada_em  TEXT,
    status         TEXT NOT NULL,             -- executando | sucesso | erro
    descricao      TEXT,                      -- período consultado ou nome do arquivo
    brutos_novos   INTEGER NOT NULL DEFAULT 0,
    brutos_iguais  INTEGER NOT NULL DEFAULT 0,
    padronizados   TEXT,                      -- JSON {entidade: quantidade}
    avisos         TEXT,                      -- JSON [texto]
    erro           TEXT
);
CREATE INDEX ix_ingestoes_fonte ON ingestoes(fonte_id, iniciada_em);

CREATE TABLE registros_brutos (
    id           INTEGER PRIMARY KEY,
    ingestao_id  INTEGER NOT NULL REFERENCES ingestoes(id) ON DELETE CASCADE,
    fonte_id     INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    entidade     TEXT NOT NULL,               -- conta_receber, linha_planilha, transacao_ofx, nfe...
    id_externo   TEXT NOT NULL,
    payload      TEXT NOT NULL,               -- JSON exatamente como veio da fonte
    hash         TEXT NOT NULL,               -- sha256 do payload: mesma versão não é regravada
    recebido_em  TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (fonte_id, entidade, id_externo, hash)
);
CREATE INDEX ix_brutos_ultima_versao ON registros_brutos(fonte_id, entidade, id_externo, id);

-- ---------- camada 2: PADRONIZADO ----------
-- Toda tabela padronizada carrega (fonte_id, id_externo) = chave natural na
-- fonte, e bruto_id = linhagem até a versão do registro bruto que a gerou.

CREATE TABLE categorias (
    id               INTEGER PRIMARY KEY,
    cliente_id       INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    nome             TEXT NOT NULL,
    tipo             TEXT NOT NULL,           -- receita | despesa
    grupo_dre        TEXT NOT NULL DEFAULT 'nao_classificado',
        -- receita_bruta | deducoes | custos | despesas_operacionais | receitas_financeiras
        -- | despesas_financeiras | impostos_sobre_lucro | outras_receitas | outras_despesas
        -- | nao_operacional | nao_classificado
    grupo_dre_manual INTEGER NOT NULL DEFAULT 0, -- 1 = definido pelo contador; ingestão não sobrescreve
    fonte_id         INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    id_externo       TEXT NOT NULL,
    bruto_id         INTEGER REFERENCES registros_brutos(id) ON DELETE SET NULL,
    UNIQUE (fonte_id, id_externo)
);

CREATE TABLE contas_bancarias (
    id                 INTEGER PRIMARY KEY,
    cliente_id         INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    nome               TEXT NOT NULL,
    banco              TEXT,
    agencia            TEXT,
    numero             TEXT,
    saldo_inicial      REAL NOT NULL DEFAULT 0,
    data_saldo_inicial TEXT,
    fonte_id           INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    id_externo         TEXT NOT NULL,
    bruto_id           INTEGER REFERENCES registros_brutos(id) ON DELETE SET NULL,
    UNIQUE (fonte_id, id_externo)
);

CREATE TABLE contrapartes (
    id          INTEGER PRIMARY KEY,
    cliente_id  INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    nome        TEXT NOT NULL,
    documento   TEXT,                         -- CPF/CNPJ só dígitos
    fonte_id    INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    id_externo  TEXT NOT NULL,
    bruto_id    INTEGER REFERENCES registros_brutos(id) ON DELETE SET NULL,
    UNIQUE (fonte_id, id_externo)
);

-- Títulos financeiros (contas a receber / a pagar): base da DRE (competência)
-- e do fluxo de caixa (pagamento).
CREATE TABLE lancamentos (
    id                 INTEGER PRIMARY KEY,
    cliente_id         INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    tipo               TEXT NOT NULL,         -- receita | despesa
    descricao          TEXT,
    valor              REAL NOT NULL,         -- valor do título, positivo
    valor_pago         REAL,                  -- pago/recebido de fato (juros, descontos)
    data_competencia   TEXT NOT NULL,
    data_vencimento    TEXT,
    data_pagamento     TEXT,                  -- NULL = em aberto
    status             TEXT NOT NULL,         -- aberto | quitado | cancelado
    categoria_id       INTEGER REFERENCES categorias(id) ON DELETE SET NULL,
    conta_bancaria_id  INTEGER REFERENCES contas_bancarias(id) ON DELETE SET NULL,
    contraparte_id     INTEGER REFERENCES contrapartes(id) ON DELETE SET NULL,
    documento          TEXT,
    fonte_id           INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    id_externo         TEXT NOT NULL,
    bruto_id           INTEGER REFERENCES registros_brutos(id) ON DELETE SET NULL,
    UNIQUE (fonte_id, id_externo)
);
CREATE INDEX ix_lanc_cliente_comp ON lancamentos(cliente_id, data_competencia);
CREATE INDEX ix_lanc_cliente_pag ON lancamentos(cliente_id, data_pagamento);

-- Movimentos do extrato bancário (OFX, CSV de banco, open finance...).
-- Diferente de lancamentos: é o que de fato passou pela conta.
CREATE TABLE movimentos_bancarios (
    id                 INTEGER PRIMARY KEY,
    cliente_id         INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    conta_bancaria_id  INTEGER REFERENCES contas_bancarias(id) ON DELETE SET NULL,
    data               TEXT NOT NULL,
    tipo               TEXT NOT NULL,         -- credito | debito
    valor              REAL NOT NULL,         -- positivo
    descricao          TEXT,
    lancamento_id      INTEGER REFERENCES lancamentos(id) ON DELETE SET NULL, -- conciliação
    fonte_id           INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    id_externo         TEXT NOT NULL,
    bruto_id           INTEGER REFERENCES registros_brutos(id) ON DELETE SET NULL,
    UNIQUE (fonte_id, id_externo)
);
CREATE INDEX ix_mov_cliente_data ON movimentos_bancarios(cliente_id, data);

CREATE TABLE notas_fiscais (
    id              INTEGER PRIMARY KEY,
    cliente_id      INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    chave           TEXT,                     -- chave de acesso (44 dígitos) quando houver
    numero          TEXT,
    serie           TEXT,
    modelo          TEXT,                     -- nfe | nfse | nfce
    tipo            TEXT NOT NULL,            -- saida (emitida pelo cliente) | entrada (recebida)
    data_emissao    TEXT NOT NULL,
    valor_total     REAL NOT NULL,
    valor_impostos  REAL,
    situacao        TEXT,                     -- autorizada | cancelada
    contraparte_id  INTEGER REFERENCES contrapartes(id) ON DELETE SET NULL,
    fonte_id        INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    id_externo      TEXT NOT NULL,
    bruto_id        INTEGER REFERENCES registros_brutos(id) ON DELETE SET NULL,
    UNIQUE (fonte_id, id_externo)
);
CREATE INDEX ix_nf_cliente_data ON notas_fiscais(cliente_id, data_emissao);

-- ---------- camada 3: ANALÍTICO (views) ----------

-- Lançamentos com nomes resolvidos: a view mais útil para perguntas livres.
CREATE VIEW vw_lancamentos AS
SELECT l.id, l.cliente_id, l.tipo, l.descricao, l.valor, l.valor_pago,
       l.data_competencia, substr(l.data_competencia, 1, 7) AS competencia,
       l.data_vencimento, l.data_pagamento, substr(l.data_pagamento, 1, 7) AS mes_pagamento,
       l.status, l.documento,
       c.nome AS categoria, COALESCE(c.grupo_dre, 'nao_classificado') AS grupo_dre,
       cp.nome AS contraparte, cb.nome AS conta_bancaria,
       f.tipo AS fonte_tipo, f.nome AS fonte
FROM lancamentos l
LEFT JOIN categorias c ON c.id = l.categoria_id
LEFT JOIN contrapartes cp ON cp.id = l.contraparte_id
LEFT JOIN contas_bancarias cb ON cb.id = l.conta_bancaria_id
JOIN fontes f ON f.id = l.fonte_id;

-- DRE gerencial por mês (regime de competência), uma linha por grupo.
CREATE VIEW vw_dre_mensal AS
SELECT cliente_id, competencia, grupo_dre,
       ROUND(SUM(valor), 2) AS valor,
       COUNT(*) AS qtd_lancamentos
FROM vw_lancamentos
WHERE status <> 'cancelado' AND grupo_dre <> 'nao_operacional'
GROUP BY cliente_id, competencia, grupo_dre;

-- Fluxo de caixa realizado por mês (regime de caixa).
CREATE VIEW vw_fluxo_caixa_mensal AS
SELECT cliente_id, mes_pagamento AS mes,
       ROUND(SUM(CASE WHEN tipo = 'receita' THEN COALESCE(valor_pago, valor) ELSE 0 END), 2) AS entradas,
       ROUND(SUM(CASE WHEN tipo = 'despesa' THEN COALESCE(valor_pago, valor) ELSE 0 END), 2) AS saidas,
       ROUND(SUM(CASE WHEN tipo = 'receita' THEN 1 ELSE -1 END * COALESCE(valor_pago, valor)), 2) AS saldo
FROM vw_lancamentos
WHERE status = 'quitado' AND data_pagamento IS NOT NULL
GROUP BY cliente_id, mes_pagamento;

-- Títulos em aberto com dias de atraso relativos a hoje.
CREATE VIEW vw_titulos_abertos AS
SELECT id, cliente_id, tipo, descricao, valor, data_vencimento, contraparte, categoria,
       CAST(julianday('now') - julianday(data_vencimento) AS INTEGER) AS dias_atraso
FROM vw_lancamentos
WHERE status = 'aberto';
