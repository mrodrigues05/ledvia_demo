-- Arquivos originais fora do banco (dados::armazem, endereçados pelo sha256). O banco fica só
-- com os metadados: armazenado = 'externo' e bytes vazio. Linhas antigas ('banco') são movidas
-- em segundo plano por memoria_leitura::mover_para_armazem e continuam legíveis até lá.
-- (Sem recriar a tabela: no SQLite isso dispararia o ON DELETE CASCADE de quem a referencia.)
ALTER TABLE arquivos_enviados ADD COLUMN armazenado TEXT NOT NULL DEFAULT 'banco' CHECK (armazenado IN ('banco', 'externo'));
CREATE INDEX ix_arquivos_sha ON arquivos_enviados(sha256);
