-- O que mudou numa ação ("CNPJ: 12.345.678/0001-95 → 98.765.432/0001-98"), quando a rota informa.
-- O registro sobrevive à exclusão do cliente, o detalhe não: `lgpd::excluir` apaga.
ALTER TABLE auditoria ADD COLUMN detalhe TEXT;
