-- Honorários do escritório e cobrança do mês por Pix (demanda L8).
-- O valor de cada cobrança sai do código (`dados::honorarios`); aqui fica o cadastro, os serviços
-- avulsos, a cobrança gerada (com a conta do valor) e quem marcou envio e pagamento.

-- equipe que vê os honorários (o sócio sempre vê; só ele cadastra)
ALTER TABLE usuarios ADD COLUMN ve_honorarios INTEGER NOT NULL DEFAULT 0;

-- a chave Pix do escritório, para o Pix copia e cola estático
CREATE TABLE pix_escritorio (
    escritorio_id  INTEGER PRIMARY KEY REFERENCES escritorios(id) ON DELETE CASCADE,
    chave          TEXT NOT NULL,
    recebedor      TEXT NOT NULL,
    cidade         TEXT NOT NULL,
    atualizado_em  TEXT NOT NULL DEFAULT (datetime('now')),
    atualizado_por TEXT
);

CREATE TABLE honorarios (
    cliente_id      INTEGER PRIMARY KEY REFERENCES clientes(id) ON DELETE CASCADE,
    valor_centavos  INTEGER NOT NULL CHECK (valor_centavos > 0),
    dia_vencimento  INTEGER NOT NULL CHECK (dia_vencimento BETWEEN 1 AND 31),
    inicio          TEXT NOT NULL,              -- AAAA-MM: primeiro mês cobrado
    reajuste        TEXT NOT NULL DEFAULT 'nenhum' CHECK (reajuste IN ('nenhum', 'indice', 'fixo')),
    indice          TEXT,                       -- nome do índice, digitado à mão (IPCA, IGP-M...)
    reajuste_pontos INTEGER,                    -- próximo reajuste em centésimos de ponto (450 = 4,50%)
    mes_reajuste    INTEGER CHECK (mes_reajuste BETWEEN 1 AND 12),
    ultimo_reajuste TEXT,                       -- AAAA-MM
    ativo           INTEGER NOT NULL DEFAULT 1,
    atualizado_em   TEXT NOT NULL DEFAULT (datetime('now')),
    atualizado_por  TEXT
);

CREATE TABLE cobrancas (
    id              INTEGER PRIMARY KEY,
    cliente_id      INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia     TEXT NOT NULL,              -- AAAA-MM
    vencimento      TEXT NOT NULL,              -- AAAA-MM-DD
    mensal_centavos INTEGER NOT NULL,
    extras_centavos INTEGER NOT NULL DEFAULT 0,
    valor_centavos  INTEGER NOT NULL,
    conta           TEXT NOT NULL,              -- como o valor foi formado (reajuste, avulsos)
    txid            TEXT NOT NULL UNIQUE,       -- identificador no Pix
    enviada_em      TEXT,
    enviada_por     TEXT,
    paga_em         TEXT,                       -- marcado à mão pelo escritório
    paga_por        TEXT,
    criado_em       TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, competencia)
);
CREATE INDEX ix_cobrancas_vencimento ON cobrancas (vencimento);

CREATE TABLE honorarios_extras (
    id             INTEGER PRIMARY KEY,
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia    TEXT NOT NULL,               -- AAAA-MM da cobrança em que entra
    descricao      TEXT NOT NULL,
    valor_centavos INTEGER NOT NULL CHECK (valor_centavos > 0),
    criado_em      TEXT NOT NULL DEFAULT (datetime('now')),
    criado_por     TEXT
);
CREATE INDEX ix_honorarios_extras ON honorarios_extras (cliente_id, competencia);
