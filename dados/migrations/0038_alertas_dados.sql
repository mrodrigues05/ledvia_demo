-- Alertas de saúde dos dados já enviados aos sócios (dados::saude_dados). A chave identifica
-- o episódio (ex.: fonte 7 desatualizada desde a ingestão X): o mesmo problema avisa uma vez;
-- quando ele se resolve, a chave sai e um novo episódio volta a avisar.
CREATE TABLE alertas_dados (
    chave        TEXT PRIMARY KEY,
    cliente_id   INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    criado_em    TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX ix_alertas_dados_cliente ON alertas_dados(cliente_id);
