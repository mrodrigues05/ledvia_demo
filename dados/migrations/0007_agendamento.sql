-- Sincronização agendada das fontes de API e saúde de cada fonte.
ALTER TABLE fontes ADD COLUMN agendamento TEXT NOT NULL DEFAULT 'manual'; -- manual | horaria | diaria
ALTER TABLE fontes ADD COLUMN proxima_execucao TEXT;                      -- UTC 'AAAA-MM-DD HH:MM:SS'
ALTER TABLE fontes ADD COLUMN ultimo_erro TEXT;
ALTER TABLE fontes ADD COLUMN falhas_seguidas INTEGER NOT NULL DEFAULT 0;
CREATE INDEX ix_fontes_agenda ON fontes(agendamento, proxima_execucao);
