-- Última conferência de qualidade dos dados de cada cliente (dados::conferencia). Recalculada
-- depois de cada leitura; guarda só o estado atual, em JSON (lista de achados com R$ e a conta).
CREATE TABLE conferencias_dados (
    cliente_id    INTEGER PRIMARY KEY REFERENCES clientes(id) ON DELETE CASCADE,
    calculado_em  TEXT NOT NULL DEFAULT (datetime('now')),
    achados       TEXT NOT NULL
);
