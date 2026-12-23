-- Revisão dos índices, medida no cliente de 200 mil lançamentos: o plano de todas as consultas
-- que o servidor executa (rotas, importação de planilha e OFX, conferência) antes e depois.
--
-- Saem os índices que são o começo exato de outro índice da mesma tabela: o maior atende as
-- mesmas buscas (só 4 consultas mudaram de plano, todas para o índice que cobre o removido).
DROP INDEX IF EXISTS ix_fontes_cliente;        -- coberto por ix_fontes_estrutura (cliente_id, tipo, chave_estrutura)
DROP INDEX IF EXISTS idx_orcamentos_cliente;   -- coberto por UNIQUE (cliente_id, competencia, grupo_dre)
DROP INDEX IF EXISTS ix_importacoes_estado;    -- coberto por ix_importacoes_fila (estado, arrendada_ate)

-- Ficam, apesar de parecerem sobrar (o teste dados::indices::testes trava estes pontos):
-- * ix_lanc_cliente_tipo_valor: nenhuma consulta do código usa, mas o SQL do assistente usa
--   ("despesas acima de R$ 10 mil", "maiores despesas"): sem ele, 0,01 ms vira 80 a 160 ms.
-- * ix_lanc_centavos: duplicidade entre fontes pelo valor ao centavo (518 ms com ele, 684 ms
--   usando só o índice por valor).
-- * ix_brutos_ultima_versao: reprocessar a camada bruta (última versão de cada registro).
-- * Os índices sem uso nas rotas medidas protegem regras de unicidade ou servem a caminhos que
--   não passam pelas rotas (agendador, sessões, fila de e-mails).
