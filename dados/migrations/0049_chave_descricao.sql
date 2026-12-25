-- Chave da descrição (as duas primeiras palavras normalizadas, ver higiene::chave_descricao),
-- calculada em Rust e guardada: o histórico de categorias lê só as chaves que interessam
-- em vez de normalizar todas as descrições do cliente a cada pedido (200 mil: 1,9 s → ms).
-- NULL = ainda não calculada; '' = descrição sem chave.
ALTER TABLE lancamentos ADD COLUMN chave_descricao TEXT;
-- A chave vem primeiro: assim o índice só serve às buscas por chave e não disputa
-- com ix_lanc_cobertura as consultas que filtram só pelo cliente.
CREATE INDEX ix_lanc_chave_desc ON lancamentos (chave_descricao, cliente_id, tipo, status, categoria_id, data_competencia);
CREATE TRIGGER tr_lanc_chave_desc AFTER UPDATE OF descricao ON lancamentos
WHEN NEW.descricao IS NOT OLD.descricao
BEGIN
    UPDATE lancamentos SET chave_descricao = NULL WHERE id = NEW.id;
END;
