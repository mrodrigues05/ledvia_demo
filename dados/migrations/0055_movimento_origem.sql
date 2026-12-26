-- De onde veio o movimento: do banco (OFX) ou do que foi lançado e baixado no ERP (Omie).
-- O extrato do ERP é escrito pelas mesmas baixas que quitam os títulos: ligar um ao outro seria
-- conferir o ERP com ele mesmo. Por isso o próprio banco de dados recusa a conciliação de 'erp'.
ALTER TABLE movimentos_bancarios ADD COLUMN origem TEXT NOT NULL DEFAULT 'banco'
    CHECK (origem IN ('banco', 'erp') AND (origem = 'banco' OR lancamento_id IS NULL));
