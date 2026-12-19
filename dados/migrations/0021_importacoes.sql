-- Importação de planilha em duas fases: a leitura (IA + motor) gera uma
-- PRÉVIA que o contador revisa (empresas, destino, contas); só ao confirmar
-- os dados entram na base. As etapas ficam gravadas enquanto acontecem.
CREATE TABLE importacoes (
    id               INTEGER PRIMARY KEY,
    escritorio_id    INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    cliente_id       INTEGER REFERENCES clientes(id) ON DELETE SET NULL, -- destino pedido (ou o do acesso de cliente)
    restrito_cliente INTEGER NOT NULL DEFAULT 0,                        -- enviada por acesso de cliente
    usuario          TEXT,
    arquivo_id       INTEGER REFERENCES arquivos_enviados(id) ON DELETE CASCADE,
    nome             TEXT NOT NULL,
    estado           TEXT NOT NULL,  -- lendo | revisao | gravando | concluida | erro | descartada
    etapas           TEXT NOT NULL DEFAULT '[]',
    previa           TEXT,
    resultado        TEXT,
    erro             TEXT,
    criada_em        TEXT NOT NULL DEFAULT (datetime('now')),
    atualizada_em    TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_importacoes_escritorio ON importacoes (escritorio_id, criada_em);
CREATE INDEX ix_importacoes_estado ON importacoes (estado);
