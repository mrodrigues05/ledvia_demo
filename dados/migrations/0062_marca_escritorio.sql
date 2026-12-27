-- Nome e logo do escritório no relatório do cliente (PDF e Excel).
-- Tabela à parte: o logo é um blob e não pode ir junto em cada consulta de `escritorios`.
CREATE TABLE marca_escritorio (
    escritorio_id INTEGER PRIMARY KEY REFERENCES escritorios(id) ON DELETE CASCADE,
    nome          TEXT,                 -- NULL = o nome do cadastro do escritório
    logo          BLOB,                 -- PNG ou JPEG conferido e limpo por `dados::marca`
    logo_tipo     TEXT CHECK (logo_tipo IN ('image/png', 'image/jpeg')),
    logo_largura  INTEGER,
    logo_altura   INTEGER,
    logo_versao   TEXT,                 -- começo do sha256 do arquivo guardado
    CHECK ((logo IS NULL) = (logo_tipo IS NULL) AND (logo IS NULL) = (logo_versao IS NULL)
       AND (logo IS NULL) = (logo_largura IS NULL) AND (logo IS NULL) = (logo_altura IS NULL))
);
