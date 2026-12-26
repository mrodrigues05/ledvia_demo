-- Versão das regras de classificação já aplicada às categorias gravadas. O grupo da DRE fica
-- gravado na categoria; quando as regras do motor mudam, `plano_contas::atualizar_automaticas`
-- refaz, uma vez por versão, só o que o código classificou.
CREATE TABLE regras_aplicadas (
    regra       TEXT NOT NULL,
    versao      INTEGER NOT NULL,
    aplicada_em TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (regra, versao)
);
