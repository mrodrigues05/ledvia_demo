-- Atividades do cliente no Lucro Presumido, escolhidas pelo escritório: lista de
-- {"atividade", "parte_pontos"} (10.000 = 100% da receita). NULL = não informado.
ALTER TABLE clientes ADD COLUMN atividades_presumido TEXT CHECK (atividades_presumido IS NULL OR json_valid(atividades_presumido));
