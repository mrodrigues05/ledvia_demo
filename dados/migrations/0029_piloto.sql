-- Instrumentação do piloto: medir antes de afirmar.
-- Tudo aqui é medição; nada altera números de cliente.

-- Minutos que o revisor declara ter gasto na revisão (opcional, no botão "revisar").
ALTER TABLE fechamentos ADD COLUMN minutos_revisao INTEGER;

-- Parâmetros do piloto por escritório: metas do gate de 30 dias e a mensalidade
-- por CNPJ (para comparar com o custo da IA).
CREATE TABLE piloto_configuracao (
    escritorio_id         INTEGER PRIMARY KEY REFERENCES escritorios(id) ON DELETE CASCADE,
    inicio                TEXT,                         -- AAAA-MM-DD: começo do piloto
    mensalidade_centavos  INTEGER,                      -- honorário mensal médio por CNPJ, em centavos de R$
    cotacao_dolar         REAL NOT NULL DEFAULT 5.5,    -- R$ por US$, para converter o custo da IA
    meta_queda_tempo      REAL NOT NULL DEFAULT 0.40,   -- queda do tempo de revisão vs. mês zero
    meta_sem_edicao       REAL NOT NULL DEFAULT 0.60,   -- fechamentos revisados sem editar o texto
    meta_aprovacao        REAL NOT NULL DEFAULT 0.50,   -- propostas aprovadas / decididas
    meta_custo            REAL NOT NULL DEFAULT 0.10,   -- custo da IA / mensalidade por CNPJ (teto)
    atualizado_em         TEXT NOT NULL DEFAULT (datetime('now'))
);

-- "Mês zero": quanto tempo um fechamento leva hoje, sem a Ledvia, medido à mão.
CREATE TABLE piloto_linha_de_base (
    id                     INTEGER PRIMARY KEY,
    escritorio_id          INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    cliente_id             INTEGER REFERENCES clientes(id) ON DELETE CASCADE, -- NULL = média do escritório
    competencia            TEXT,                        -- AAAA-MM medido
    minutos_por_fechamento INTEGER NOT NULL CHECK (minutos_por_fechamento > 0),
    observacao             TEXT,
    registrada_por         TEXT,
    registrada_em          TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_piloto_base ON piloto_linha_de_base(escritorio_id);

-- Ocorrências de qualidade. "numero_errado_ao_cliente" é o critério de parada.
CREATE TABLE piloto_ocorrencias (
    id             INTEGER PRIMARY KEY,
    escritorio_id  INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    cliente_id     INTEGER REFERENCES clientes(id) ON DELETE SET NULL,
    competencia    TEXT,
    tipo           TEXT NOT NULL CHECK (tipo IN ('numero_errado_ao_cliente', 'erro_pego_na_revisao', 'outro')),
    descricao      TEXT NOT NULL,
    registrada_por TEXT,
    registrada_em  TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_piloto_ocorrencias ON piloto_ocorrencias(escritorio_id, registrada_em);

-- Sinais leves de uso (ex.: "este alerta gerou ação").
CREATE TABLE piloto_eventos (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    cliente_id    INTEGER REFERENCES clientes(id) ON DELETE SET NULL,
    usuario       TEXT,
    tipo          TEXT NOT NULL,                        -- validado no código
    referencia    TEXT,
    criado_em     TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_piloto_eventos ON piloto_eventos(escritorio_id, criado_em);
