-- Fila segura com vários servidores: quem executa uma importação "arrenda"
-- o registro por um tempo e renova enquanto trabalha. Se o servidor cair, o
-- arrendamento vence e outro servidor retoma. Sem isso, um servidor que
-- reiniciasse retomaria uma importação que outro ainda estava executando.
ALTER TABLE importacoes ADD COLUMN trabalhador TEXT;
ALTER TABLE importacoes ADD COLUMN arrendada_ate TEXT;
CREATE INDEX ix_importacoes_fila ON importacoes (estado, arrendada_ate);
