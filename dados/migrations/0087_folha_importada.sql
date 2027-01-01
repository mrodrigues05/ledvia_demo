-- L7: resumo da folha importado. Uma linha por cliente e competência (lançar de novo substitui):
-- o arquivo de origem, os totais conferidos, os títulos gerados (com as contas) e a leitura do
-- pipeline que os gravou. Os títulos em si ficam em `lancamentos`, na fonte "Resumo da folha".
CREATE TABLE folhas_importadas (
    id           INTEGER PRIMARY KEY,
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia  TEXT NOT NULL,
    arquivo_id   INTEGER REFERENCES arquivos_enviados(id) ON DELETE SET NULL,
    nome         TEXT NOT NULL,
    funcionarios INTEGER NOT NULL DEFAULT 0,
    totais       TEXT NOT NULL,
    titulos      TEXT NOT NULL,
    ingestao_id  INTEGER REFERENCES ingestoes(id) ON DELETE SET NULL,
    gravada_por  TEXT,
    gravada_em   TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, competencia)
);
CREATE INDEX ix_folhas_importadas_ingestao ON folhas_importadas (ingestao_id);
