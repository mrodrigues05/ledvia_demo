-- Ações que a IA (assistente, preparar o mês, rotinas) PROPÕE e o contador aprova.
-- A IA só escreve aqui; quem executa é o código, depois da aprovação, pelas
-- mesmas funções das telas. O resumo é montado pelo código a partir dos
-- parâmetros validados; o motivo é o texto da IA.
CREATE TABLE acoes_propostas (
    id             INTEGER PRIMARY KEY,
    escritorio_id  INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    tipo           TEXT NOT NULL,      -- reclassificar_conta | pedir_ao_cliente | ignorar_duplicidade | gerar_fechamento
    parametros     TEXT NOT NULL,      -- JSON validado
    resumo         TEXT NOT NULL,
    motivo         TEXT,
    origem         TEXT NOT NULL,      -- chat | preparar_mes | rotina
    referencia     TEXT,               -- conversa:12, preparo:3, rotina:5
    estado         TEXT NOT NULL DEFAULT 'pendente', -- pendente | executando | aprovada | recusada | falhou
    criada_por     TEXT,
    decidida_por   TEXT,
    decidida_em    TEXT,
    resultado      TEXT,
    erro           TEXT,
    criada_em      TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_acoes_escritorio ON acoes_propostas(escritorio_id, estado, id);
-- a mesma ação pendente não entra duas vezes (preparar o mês pode rodar de novo)
CREATE UNIQUE INDEX ux_acoes_pendentes ON acoes_propostas(cliente_id, tipo, parametros) WHERE estado = 'pendente';
