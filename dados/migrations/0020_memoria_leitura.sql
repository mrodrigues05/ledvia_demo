-- Memória da leitura de planilhas, por escritório.
-- 1) A leitura (mapeamento) de cada ESTRUTURA de arquivo: no mês seguinte, o
--    mesmo relatório é lido pelo motor direto, sem chamar a IA.
CREATE TABLE leituras_memorizadas (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    impressao     TEXT NOT NULL,
    mapeamento    TEXT NOT NULL,             -- motor::planilha::Mapeamento (JSON)
    empresas      TEXT,                      -- sugestões de enquadramento da IA (JSON)
    origem        TEXT NOT NULL,             -- ia | regras | contador
    exemplo       TEXT,                      -- nome do arquivo que originou
    usos          INTEGER NOT NULL DEFAULT 0,
    criada_em     TEXT NOT NULL DEFAULT (datetime('now')),
    usada_em      TEXT,
    UNIQUE (escritorio_id, impressao)
);

-- 2) A classificação de cada conta/descrição. A correção do contador
--    (origem 'contador') prevalece sobre a IA e vale para os próximos envios.
--    Chave "cat:<nome normalizado>" = correção feita no plano de contas.
CREATE TABLE classes_memorizadas (
    escritorio_id INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    chave         TEXT NOT NULL,
    categoria     TEXT,
    grupo         TEXT NOT NULL,
    tipo          TEXT NOT NULL,
    origem        TEXT NOT NULL,             -- ia | contador
    atualizada_em TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (escritorio_id, chave)
);

-- 3) O arquivo original de cada envio, para rastrear e reler com uma leitura
--    melhor. (Em produção com volume, mover os bytes para armazenamento de objetos.)
CREATE TABLE arquivos_enviados (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    nome          TEXT NOT NULL,
    sha256        TEXT NOT NULL,
    tamanho       INTEGER NOT NULL,
    bytes         BLOB NOT NULL,
    impressao     TEXT NOT NULL,
    enviado_por   TEXT,
    enviado_em    TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (escritorio_id, sha256)
);
CREATE TABLE arquivo_clientes (
    arquivo_id INTEGER NOT NULL REFERENCES arquivos_enviados(id) ON DELETE CASCADE,
    cliente_id INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    PRIMARY KEY (arquivo_id, cliente_id)
);
