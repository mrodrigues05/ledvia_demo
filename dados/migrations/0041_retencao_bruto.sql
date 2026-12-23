-- Retenção da camada bruta (dados::retencao): cada execução fica registrada, para mostrar
-- quando e quanto foi apagado (prestação de contas da LGPD).
CREATE TABLE retencao_execucoes (
    id          INTEGER PRIMARY KEY,
    executada_em TEXT NOT NULL DEFAULT (datetime('now')),
    anos        INTEGER NOT NULL,
    corte       TEXT NOT NULL,       -- versões substituídas antes desta data saem
    removidos   INTEGER NOT NULL,
    ms          INTEGER NOT NULL
);
-- Achar as versões antigas sem ler a tabela toda.
CREATE INDEX ix_brutos_recebido ON registros_brutos (recebido_em);
