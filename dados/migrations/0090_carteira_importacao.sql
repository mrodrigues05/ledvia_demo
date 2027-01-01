-- Migração da carteira (demanda L9): a lista de clientes exportada pelo sistema contábil anterior
-- (Domínio, Questor, Alterdata, Contmatic ou a planilha do escritório) entra de uma vez.

-- O que essas listas costumam trazer e o cadastro ainda não guardava. O contato do responsável
-- (nome, e-mail e telefone) é DADO PESSOAL: como o resto da linha de `clientes`, sai na exportação
-- da empresa e é apagado com ela (ver `dados/src/lgpd/inventario.rs`).
ALTER TABLE clientes ADD COLUMN inscricao_estadual TEXT;
ALTER TABLE clientes ADD COLUMN inscricao_municipal TEXT;
ALTER TABLE clientes ADD COLUMN municipio TEXT;
ALTER TABLE clientes ADD COLUMN uf TEXT CHECK (uf IS NULL OR (length(uf) = 2 AND uf NOT GLOB '*[^A-Z]*'));
-- código da empresa no sistema de onde veio (o "código" da lista do Domínio, por exemplo)
ALTER TABLE clientes ADD COLUMN codigo_origem TEXT;
ALTER TABLE clientes ADD COLUMN responsavel_nome TEXT;
ALTER TABLE clientes ADD COLUMN responsavel_email TEXT;
ALTER TABLE clientes ADD COLUMN responsavel_telefone TEXT;

-- A estrutura de cada arquivo de carteira já conferida pelo escritório: o próximo arquivo com o
-- mesmo cabeçalho já vem com as colunas e os nomes de regime lidos do mesmo jeito.
CREATE TABLE carteira_leituras (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    impressao     TEXT NOT NULL,
    mapeamento    TEXT NOT NULL CHECK (json_valid(mapeamento)),  -- colunas e regimes (sem dado de empresa)
    exemplo       TEXT,                                          -- nome do arquivo que originou
    usos          INTEGER NOT NULL DEFAULT 0,
    criada_em     TEXT NOT NULL DEFAULT (datetime('now')),
    usada_em      TEXT,
    UNIQUE (escritorio_id, impressao)
);

-- Cada importação em lote, para desfazer.
CREATE TABLE carteira_importacoes (
    id            INTEGER PRIMARY KEY,
    escritorio_id INTEGER NOT NULL REFERENCES escritorios(id) ON DELETE CASCADE,
    usuario_id    INTEGER REFERENCES usuarios(id) ON DELETE SET NULL,
    arquivo       TEXT NOT NULL,
    criados       INTEGER NOT NULL,
    atualizados   INTEGER NOT NULL,
    criada_em     TEXT NOT NULL DEFAULT (datetime('now')),
    desfeita_em   TEXT
);
CREATE INDEX ix_carteira_importacoes_escritorio ON carteira_importacoes (escritorio_id, id);

-- O que a importação fez em cada cliente. `antes` e `depois` = só os campos trocados (JSON):
-- desfazer volta o `antes` só no campo que ainda está como a importação deixou.
CREATE TABLE carteira_importacao_clientes (
    importacao_id INTEGER NOT NULL REFERENCES carteira_importacoes(id) ON DELETE CASCADE,
    cliente_id    INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    acao          TEXT NOT NULL CHECK (acao IN ('criado', 'atualizado')),
    antes         TEXT CHECK (antes IS NULL OR json_valid(antes)),
    depois        TEXT CHECK (depois IS NULL OR json_valid(depois)),
    PRIMARY KEY (importacao_id, cliente_id)
);
CREATE INDEX ix_carteira_importacao_clientes_cliente ON carteira_importacao_clientes (cliente_id);
