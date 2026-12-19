-- vw_dre_mensal passa a separar por `tipo`: lançamentos sem categoria
-- ('nao_classificado') misturavam receitas e despesas numa mesma linha.
DROP VIEW vw_dre_mensal;
CREATE VIEW vw_dre_mensal AS
SELECT cliente_id, competencia, grupo_dre, tipo,
       ROUND(SUM(valor), 2) AS valor,
       COUNT(*) AS qtd_lancamentos
FROM vw_lancamentos
WHERE status <> 'cancelado' AND grupo_dre <> 'nao_operacional'
GROUP BY cliente_id, competencia, grupo_dre, tipo;
