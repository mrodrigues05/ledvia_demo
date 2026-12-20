-- Rotinas do escritório descritas em português. A IA só traduz o texto num
-- PLANO feito de blocos de um catálogo fixo; o contador revisa e salva; o
-- código executa no horário. Nenhum bloco altera a base: cada um roda o
-- preparo do mês, gera rascunhos de fechamento ou deixa propostas.
CREATE TABLE rotinas (
    id              INTEGER PRIMARY KEY,
    escritorio_id   INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    nome            TEXT NOT NULL,
    texto_original  TEXT,                 -- o que o contador escreveu
    plano           TEXT NOT NULL,        -- JSON validado (agenda, passos, clientes)
    ativa           INTEGER NOT NULL DEFAULT 1,
    criada_por      TEXT,
    criada_em       TEXT NOT NULL DEFAULT (datetime('now')),
    ultima_execucao TEXT                  -- data (AAAA-MM-DD) da última execução agendada
);
CREATE INDEX ix_rotinas_escritorio ON rotinas(escritorio_id);

CREATE TABLE rotina_execucoes (
    id          INTEGER PRIMARY KEY,
    rotina_id   INTEGER NOT NULL REFERENCES rotinas(id) ON DELETE CASCADE,
    origem      TEXT NOT NULL,            -- agendada | manual
    iniciada_em TEXT NOT NULL DEFAULT (datetime('now')),
    resultado   TEXT NOT NULL,            -- JSON: [texto por passo]
    erro        TEXT
);
CREATE INDEX ix_rotina_execucoes ON rotina_execucoes(rotina_id, id);
