-- Data de abertura da empresa (AAAA-MM-DD), opcional. O RBT12 do 1º ano de atividade usa a média
-- de todos os meses desde a abertura (LC 123, art. 18, §§ 1º-2º).
ALTER TABLE clientes ADD COLUMN data_abertura TEXT;
