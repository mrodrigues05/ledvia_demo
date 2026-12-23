-- Contrato dos conectores em produção (dados::contrato): o perfil de cada envio (quanto de cada
-- campo importante veio preenchido) e, por fonte, desde quando a referência vale (aceitar uma
-- mudança legítima da API recomeça a referência).
ALTER TABLE ingestoes ADD COLUMN perfil TEXT;
ALTER TABLE fontes ADD COLUMN contrato_desde TEXT;
