-- Comparação com empresas do mesmo CNAE (benchmark).
-- CNAE principal da empresa: 7 dígitos, sem pontuação (ex.: 1091102).
ALTER TABLE clientes ADD COLUMN cnae TEXT CHECK (cnae IS NULL OR (length(cnae) = 7 AND cnae NOT GLOB '*[^0-9]*'));
CREATE INDEX idx_clientes_cnae ON clientes(substr(cnae, 1, 2)) WHERE cnae IS NOT NULL;

-- Rede de comparação: o escritório que participa empresta os totais anônimos
-- das suas empresas e passa a comparar com as dos outros participantes.
ALTER TABLE configuracao_escritorio ADD COLUMN benchmark_rede INTEGER NOT NULL DEFAULT 0 CHECK (benchmark_rede IN (0, 1));

-- Base de referência: totais de 12 meses de empresas sem cadastro (ex.: a base
-- fictícia da demonstração). Só totais; nada identifica uma empresa.
CREATE TABLE benchmark_referencia (
    id                     INTEGER PRIMARY KEY,
    cnae                   TEXT NOT NULL CHECK (length(cnae) = 7),
    fonte                  TEXT NOT NULL,
    receita_bruta          INTEGER NOT NULL,
    deducoes               INTEGER NOT NULL DEFAULT 0,
    custos                 INTEGER NOT NULL DEFAULT 0,
    despesas_operacionais  INTEGER NOT NULL DEFAULT 0,
    despesas_financeiras   INTEGER NOT NULL DEFAULT 0,
    resultado              INTEGER NOT NULL,
    meses                  INTEGER NOT NULL DEFAULT 12
);
CREATE INDEX idx_benchmark_referencia_cnae ON benchmark_referencia(substr(cnae, 1, 2));
