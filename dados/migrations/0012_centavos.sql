-- Dinheiro exato: o agregado mensal passa a somar CENTAVOS INTEIROS.
-- Cada lançamento é convertido uma vez para centavos (ROUND(valor*100)) e a
-- soma é inteira, então não acumula erro de ponto flutuante, nem em milhões
-- de linhas. A conversão para reais (÷100) acontece só na leitura.
DROP VIEW IF EXISTS vw_dre_agregada;
DROP TRIGGER IF EXISTS tg_agregado_inserir;
DROP TRIGGER IF EXISTS tg_agregado_excluir;
DROP TRIGGER IF EXISTS tg_agregado_alterar;
DROP TABLE agregado_mensal;

CREATE TABLE agregado_mensal (
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    competencia  TEXT NOT NULL,              -- AAAA-MM (data de competência)
    tipo         TEXT NOT NULL,              -- receita | despesa
    categoria_id INTEGER NOT NULL,           -- 0 = sem categoria
    centavos     INTEGER NOT NULL DEFAULT 0, -- soma exata, em centavos
    qtd          INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (cliente_id, competencia, tipo, categoria_id)
) WITHOUT ROWID;

INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id, centavos, qtd)
SELECT cliente_id, substr(data_competencia, 1, 7), tipo, COALESCE(categoria_id, 0),
       SUM(CAST(ROUND(valor * 100) AS INTEGER)), COUNT(*)
FROM lancamentos WHERE status <> 'cancelado'
GROUP BY 1, 2, 3, 4;

CREATE TRIGGER tg_agregado_inserir AFTER INSERT ON lancamentos WHEN NEW.status <> 'cancelado'
BEGIN
    -- sem OR IGNORE: a política de conflito do comando externo (upsert da ingestão) prevaleceria
    INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id)
    SELECT NEW.cliente_id, substr(NEW.data_competencia, 1, 7), NEW.tipo, COALESCE(NEW.categoria_id, 0)
    WHERE NOT EXISTS (SELECT 1 FROM agregado_mensal WHERE cliente_id = NEW.cliente_id
        AND competencia = substr(NEW.data_competencia, 1, 7) AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0));
    UPDATE agregado_mensal SET centavos = centavos + CAST(ROUND(NEW.valor * 100) AS INTEGER), qtd = qtd + 1
    WHERE cliente_id = NEW.cliente_id AND competencia = substr(NEW.data_competencia, 1, 7)
      AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0);
END;

CREATE TRIGGER tg_agregado_excluir AFTER DELETE ON lancamentos WHEN OLD.status <> 'cancelado'
BEGIN
    UPDATE agregado_mensal SET centavos = centavos - CAST(ROUND(OLD.valor * 100) AS INTEGER), qtd = qtd - 1
    WHERE cliente_id = OLD.cliente_id AND competencia = substr(OLD.data_competencia, 1, 7)
      AND tipo = OLD.tipo AND categoria_id = COALESCE(OLD.categoria_id, 0);
END;

CREATE TRIGGER tg_agregado_alterar
AFTER UPDATE OF cliente_id, data_competencia, tipo, categoria_id, valor, status ON lancamentos
BEGIN
    UPDATE agregado_mensal SET centavos = centavos - CAST(ROUND(OLD.valor * 100) AS INTEGER), qtd = qtd - 1
    WHERE OLD.status <> 'cancelado'
      AND cliente_id = OLD.cliente_id AND competencia = substr(OLD.data_competencia, 1, 7)
      AND tipo = OLD.tipo AND categoria_id = COALESCE(OLD.categoria_id, 0);
    INSERT INTO agregado_mensal (cliente_id, competencia, tipo, categoria_id)
    SELECT NEW.cliente_id, substr(NEW.data_competencia, 1, 7), NEW.tipo, COALESCE(NEW.categoria_id, 0)
    WHERE NEW.status <> 'cancelado' AND NOT EXISTS (SELECT 1 FROM agregado_mensal WHERE cliente_id = NEW.cliente_id
        AND competencia = substr(NEW.data_competencia, 1, 7) AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0));
    UPDATE agregado_mensal SET centavos = centavos + CAST(ROUND(NEW.valor * 100) AS INTEGER), qtd = qtd + 1
    WHERE NEW.status <> 'cancelado'
      AND cliente_id = NEW.cliente_id AND competencia = substr(NEW.data_competencia, 1, 7)
      AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0);
END;

CREATE VIEW vw_dre_agregada AS
SELECT a.cliente_id, a.competencia, COALESCE(c.grupo_dre, 'nao_classificado') AS grupo_dre, a.tipo,
       SUM(a.centavos) / 100.0 AS valor, SUM(a.qtd) AS qtd_lancamentos
FROM agregado_mensal a LEFT JOIN categorias c ON c.id = a.categoria_id
WHERE a.qtd > 0
GROUP BY a.cliente_id, a.competencia, 3, a.tipo;

-- As visões que o agente consulta também somam em centavos inteiros.
DROP VIEW vw_dre_mensal;
CREATE VIEW vw_dre_mensal AS
SELECT cliente_id, competencia, grupo_dre, tipo,
       SUM(CAST(ROUND(valor * 100) AS INTEGER)) / 100.0 AS valor,
       COUNT(*) AS qtd_lancamentos
FROM vw_lancamentos
WHERE status <> 'cancelado' AND grupo_dre <> 'nao_operacional'
GROUP BY cliente_id, competencia, grupo_dre, tipo;

DROP VIEW vw_fluxo_caixa_mensal;
CREATE VIEW vw_fluxo_caixa_mensal AS
SELECT cliente_id, mes_pagamento AS mes,
       SUM(CASE WHEN tipo = 'receita' THEN CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) ELSE 0 END) / 100.0 AS entradas,
       SUM(CASE WHEN tipo = 'despesa' THEN CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) ELSE 0 END) / 100.0 AS saidas,
       SUM(CASE WHEN tipo = 'receita' THEN 1 ELSE -1 END * CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER)) / 100.0 AS saldo
FROM vw_lancamentos
WHERE status = 'quitado' AND data_pagamento IS NOT NULL
GROUP BY cliente_id, mes_pagamento;
