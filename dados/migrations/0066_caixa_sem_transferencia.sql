-- Transferência entre contas da própria empresa não é entrada nem saída de caixa.
-- Mesma regra de dados/src/metricas.rs::caixa: desconta das duas o que aparece dos dois lados no mês
-- (a menor das duas pontas); por isso o saldo não muda.
DROP VIEW vw_fluxo_caixa_mensal;
CREATE VIEW vw_fluxo_caixa_mensal AS
SELECT cliente_id, mes,
       (e - MIN(te, ts)) / 100.0 AS entradas,
       (s - MIN(te, ts)) / 100.0 AS saidas,
       (e - s) / 100.0 AS saldo
FROM (
    SELECT cliente_id, mes,
           SUM(CASE WHEN tipo = 'receita' THEN c ELSE 0 END) AS e,
           SUM(CASE WHEN tipo = 'despesa' THEN c ELSE 0 END) AS s,
           SUM(CASE WHEN tipo = 'receita' AND transferencia THEN c ELSE 0 END) AS te,
           SUM(CASE WHEN tipo = 'despesa' AND transferencia THEN c ELSE 0 END) AS ts
    FROM (
        SELECT cliente_id, mes_pagamento AS mes, tipo,
               CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER) AS c,
               COALESCE(grupo_dre = 'nao_operacional' AND categoria LIKE '%transfer%', 0) AS transferencia
        FROM vw_lancamentos
        WHERE status = 'quitado' AND data_pagamento IS NOT NULL
    )
    GROUP BY cliente_id, mes
);
