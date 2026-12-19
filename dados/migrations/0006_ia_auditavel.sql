-- A IA não calcula: cada resposta e cada explicação de fechamento guarda a
-- conferência dos números citados contra os resultados do motor.
ALTER TABLE conversas ADD COLUMN verificacao TEXT;   -- JSON {total, verificados, nao_verificados}
ALTER TABLE fechamentos ADD COLUMN verificacao TEXT; -- idem, para a explicação do fechamento
