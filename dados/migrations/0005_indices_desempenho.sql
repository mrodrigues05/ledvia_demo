-- Desempenho em volume (medido com 100 mil e 1 milhão de lançamentos por cliente).
-- Índice de cobertura: as somas mensais (DRE, série, orçado x realizado) são
-- respondidas só pelo índice, sem abrir a tabela. Ordem das colunas: filtro
-- (cliente, data) primeiro, depois o que as consultas leem.
CREATE INDEX ix_lanc_cobertura ON lancamentos (
    cliente_id, data_competencia, tipo, status, categoria_id, fonte_id, valor, valor_pago, data_pagamento, data_vencimento
);
-- O índice antigo (cliente_id, data_competencia) é prefixo do novo: removido.
DROP INDEX IF EXISTS ix_lanc_cliente_comp;
ANALYZE;
