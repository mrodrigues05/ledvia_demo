-- Dados tributários do cliente para a estimativa do DAS do Simples Nacional.
ALTER TABLE clientes ADD COLUMN anexo_simples TEXT CHECK (anexo_simples IN ('I', 'II', 'III', 'IV', 'V'));
-- 1 = atividade sujeita ao fator R (Anexo V, ou III com folha ≥ 28% da receita).
ALTER TABLE clientes ADD COLUMN fator_r INTEGER NOT NULL DEFAULT 0;
