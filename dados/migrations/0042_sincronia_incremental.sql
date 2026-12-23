-- Sincronização agendada incremental (dados::agenda):
-- * cadastros (categorias, contas, pessoas) só uma vez por dia, ou logo depois de um título
--   chegar apontando para um cadastro que a Ledvia ainda não tem;
-- * varredura dos meses antigos que ainda têm título em aberto, um mês por sincronização.
ALTER TABLE fontes ADD COLUMN cadastros_em TEXT;
CREATE TABLE varreduras (
    fonte_id   INTEGER NOT NULL REFERENCES fontes(id) ON DELETE CASCADE,
    mes        TEXT NOT NULL,      -- AAAA-MM, pelo vencimento
    varrido_em TEXT NOT NULL,
    PRIMARY KEY (fonte_id, mes)
);
