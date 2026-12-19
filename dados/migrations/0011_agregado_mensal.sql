-- Agregado mensal por categoria, mantido por gatilhos: as somas do painel,
-- da DRE, da série e do FP&A leem dezenas de linhas em vez de varrer milhões
-- de lançamentos. A chave é a CATEGORIA (não o grupo da DRE): reclassificar
-- uma conta no plano de contas não exige recalcular nada, porque o grupo é
-- lido de `categorias` na hora da consulta. Lançamentos cancelados não entram.
CREATE TABLE agregado_mensal (
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia  TEXT NOT NULL,              -- AAAA-MM (data de competência)
    tipo         TEXT NOT NULL,              -- receita | despesa
    categoria_id INTEGER NOT NULL,           -- 0 = sem categoria
    valor        REAL NOT NULL DEFAULT 0,
    qtd          INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (cliente_id, competencia, tipo, categoria_id)
) WITHOUT ROWID;

INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id, valor, qtd)
SELECT cliente_id, substr(data_competencia, 1, 7), tipo, COALESCE(categoria_id, 0), SUM(valor), COUNT(*)
FROM lancamentos WHERE status <> 'cancelado'
GROUP BY 1, 2, 3, 4;

CREATE TRIGGER tg_agregado_inserir AFTER INSERT ON lancamentos WHEN NEW.status <> 'cancelado'
BEGIN
    -- sem OR IGNORE: a política de conflito do comando externo (upsert da ingestão) prevaleceria
    INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id)
    SELECT NEW.cliente_id, substr(NEW.data_competencia, 1, 7), NEW.tipo, COALESCE(NEW.categoria_id, 0)
    WHERE NOT EXISTS (SELECT 1 FROM agregado_mensal WHERE cliente_id = NEW.cliente_id
        AND competencia = substr(NEW.data_competencia, 1, 7) AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0));
    UPDATE agregado_mensal SET valor = valor + NEW.valor, qtd = qtd + 1
    WHERE cliente_id = NEW.cliente_id AND competencia = substr(NEW.data_competencia, 1, 7)
      AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0);
END;

CREATE TRIGGER tg_agregado_excluir AFTER DELETE ON lancamentos WHEN OLD.status <> 'cancelado'
BEGIN
    UPDATE agregado_mensal SET valor = valor - OLD.valor, qtd = qtd - 1
    WHERE cliente_id = OLD.cliente_id AND competencia = substr(OLD.data_competencia, 1, 7)
      AND tipo = OLD.tipo AND categoria_id = COALESCE(OLD.categoria_id, 0);
END;

CREATE TRIGGER tg_agregado_alterar
AFTER UPDATE OF cliente_id, data_competencia, tipo, categoria_id, valor, status ON lancamentos
BEGIN
    UPDATE agregado_mensal SET valor = valor - OLD.valor, qtd = qtd - 1
    WHERE OLD.status <> 'cancelado'
      AND cliente_id = OLD.cliente_id AND competencia = substr(OLD.data_competencia, 1, 7)
      AND tipo = OLD.tipo AND categoria_id = COALESCE(OLD.categoria_id, 0);
    INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id)
    SELECT NEW.cliente_id, substr(NEW.data_competencia, 1, 7), NEW.tipo, COALESCE(NEW.categoria_id, 0)
    WHERE NEW.status <> 'cancelado' AND NOT EXISTS (SELECT 1 FROM agregado_mensal WHERE cliente_id = NEW.cliente_id
        AND competencia = substr(NEW.data_competencia, 1, 7) AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0));
    UPDATE agregado_mensal SET valor = valor + NEW.valor, qtd = qtd + 1
    WHERE NEW.status <> 'cancelado'
      AND cliente_id = NEW.cliente_id AND competencia = substr(NEW.data_competencia, 1, 7)
      AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0);
END;

-- Uma categoria excluída leva os lançamentos para "sem categoria" (ON DELETE SET NULL
-- dispara o gatilho de UPDATE acima), então o agregado acompanha sozinho.

-- DRE mensal a partir do agregado (mesma forma de vw_dre_mensal, muito mais barata).
CREATE VIEW vw_dre_agregada AS
SELECT a.cliente_id, a.competencia, COALESCE(c.grupo_dre, 'nao_classificado') AS grupo_dre, a.tipo,
       ROUND(SUM(a.valor), 2) AS valor, SUM(a.qtd) AS qtd_lancamentos
FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
WHERE a.qtd > 0
GROUP BY a.cliente_id, a.competencia, 3, a.tipo;
