-- Índices achados na medição com um cliente de 200 mil lançamentos.

-- Duplicidade entre fontes: o par é procurado pelo mesmo valor ao centavo.
-- A expressão é a mesma da consulta (dados::duplicidades), para o índice valer;
-- sem ele a busca compara cada lançamento com todos os outros.
CREATE INDEX ix_lanc_centavos ON lancamentos (cliente_id, tipo, CAST(ROUND(valor * 100) AS INTEGER));

-- Sugestão de categoria: histórico por descrição lido só do índice.
CREATE INDEX ix_lanc_hist_descricao ON lancamentos (cliente_id, tipo, descricao, categoria_id, status)
    WHERE categoria_id IS NOT NULL AND descricao IS NOT NULL;

-- Títulos em aberto (caixa de 13 semanas, pendências): poucos perto do total.
CREATE INDEX ix_lanc_abertos ON lancamentos (cliente_id) WHERE status = 'aberto';

-- Estatísticas para o planejador escolher entre os índices novos e os antigos.
ANALYZE;
