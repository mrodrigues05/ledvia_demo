-- Capacidade na página Piloto: quantos fechamentos a mais cabem na mesma equipe e
-- quanto isso vale em honorários. As duas entradas são opcionais.
ALTER TABLE piloto_configuracao ADD COLUMN fechamentos_mes INTEGER;     -- fechamentos que a equipe faz por mês hoje, na carteira inteira
ALTER TABLE piloto_configuracao ADD COLUMN honorario_centavos INTEGER;  -- honorário mensal médio que o escritório cobra por cliente, em centavos
