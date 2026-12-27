-- O que o escritório informa para comparar o Simples com o Lucro Presumido (anexo de quem está
-- fora do Simples, ISS, ICMS, IPI, RAT, terceiros e folha do mês), em JSON. NULL = não informado.
ALTER TABLE clientes ADD COLUMN comparacao_regimes TEXT CHECK (comparacao_regimes IS NULL OR json_valid(comparacao_regimes));
