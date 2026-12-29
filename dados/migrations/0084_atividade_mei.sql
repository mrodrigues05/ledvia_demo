-- Atividade do MEI, escolhida pelo escritório: define o DAS-MEI fixo (INSS + ICMS e/ou ISS).
-- comercio_industria | servicos | comercio_servicos | transportador_cargas. NULL = não informado.
ALTER TABLE clientes ADD COLUMN atividade_mei TEXT;
