-- Fila de fechamentos: gerar todos de uma vez (manual ou no dia configurado)
-- e editar o texto antes de revisar, com histórico de cada edição.

-- Histórico de edições da explicação (o que estava, o que ficou, quem mudou).
CREATE TABLE fechamento_edicoes (
    id                INTEGER PRIMARY KEY,
    fechamento_id     INTEGER NOT NULL REFERENCES fechamentos(id) ON DELETE CASCADE,
    usuario_id        INTEGER REFERENCES usuarios(id) ON DELETE SET NULL,
    usuario_nome      TEXT NOT NULL,
    editado_em        TEXT NOT NULL DEFAULT (datetime('now')),
    explicacao_antes  TEXT NOT NULL,   -- JSON
    explicacao_depois TEXT NOT NULL,   -- JSON
    verificacao       TEXT             -- conferência dos números do texto editado
);
CREATE INDEX ix_fechamento_edicoes ON fechamento_edicoes (fechamento_id, id);

-- Configuração por escritório. dia_fechamento_auto: no dia D de cada mês
-- (1 a 28), gera os rascunhos do mês anterior de todos os clientes.
CREATE TABLE configuracao_escritorio (
    escritorio_id        INTEGER PRIMARY KEY REFERENCES escritorios(id) ON DELETE CASCADE,
    dia_fechamento_auto  INTEGER CHECK (dia_fechamento_auto BETWEEN 1 AND 28)
);

-- Cada execução de "gerar todos".
CREATE TABLE lotes_fechamento (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    competencia   TEXT NOT NULL,
    origem        TEXT NOT NULL CHECK (origem IN ('manual', 'automatico')),
    iniciado_por  TEXT,
    iniciado_em   TEXT NOT NULL DEFAULT (datetime('now')),
    concluido_em  TEXT,
    total         INTEGER NOT NULL DEFAULT 0,
    gerados       INTEGER NOT NULL DEFAULT 0,
    pulados       INTEGER NOT NULL DEFAULT 0,  -- já revisados
    falhas        INTEGER NOT NULL DEFAULT 0,
    detalhes      TEXT                          -- JSON: [{cliente_id, nome, resultado, erro}]
);
CREATE INDEX ix_lotes_escritorio ON lotes_fechamento (escritorio_id, id);
-- No máximo um lote automático por escritório e competência.
CREATE UNIQUE INDEX ux_lote_automatico ON lotes_fechamento (escritorio_id, competencia) WHERE origem = 'automatico';
