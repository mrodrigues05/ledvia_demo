-- Importação em segundo plano: a decisão do contador fica guardada para a
-- gravação poder ser retomada se o servidor reiniciar no meio.
ALTER TABLE importacoes ADD COLUMN decisao TEXT;
ALTER TABLE importacoes ADD COLUMN tentativas INTEGER NOT NULL DEFAULT 0;
