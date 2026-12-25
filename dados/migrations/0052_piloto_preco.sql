-- Preço por cliente fechado (página Piloto, conversa do dia 30). mensalidade_centavos passa a
-- ser o preço da Ledvia por cliente fechado; as duas entradas novas são do escritório e opcionais.
ALTER TABLE piloto_configuracao ADD COLUMN custo_hora_centavos INTEGER;           -- custo da hora da equipe, em centavos
ALTER TABLE piloto_configuracao ADD COLUMN adicional_plataforma_centavos INTEGER; -- o que o escritório já paga por cliente às plataformas, em centavos
