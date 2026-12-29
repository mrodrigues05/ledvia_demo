-- Notas direto do governo (demanda L1): o certificado digital A1 do cliente busca as NF-e na
-- Distribuição DF-e da SEFAZ (Ambiente Nacional) e as NFS-e no Ambiente de Dados Nacional.

-- Um certificado por cliente. O arquivo nunca fica aberto: `identidade_cifrada` é a chave
-- privada e a cadeia em PEM, cifradas pelo cofre (CHAVE_CREDENCIAIS). A senha do .pfx não fica.
-- A tela vê só titular, documento e validade.
CREATE TABLE certificados_cliente (
    cliente_id         INTEGER PRIMARY KEY REFERENCES clientes(id) ON DELETE CASCADE,
    titular            TEXT NOT NULL,
    documento          TEXT NOT NULL,      -- CNPJ (ou CPF) que consta no certificado
    valido_ate         TEXT NOT NULL,      -- AAAA-MM-DD
    uf                 TEXT NOT NULL,      -- código IBGE da UF do cliente (cUFAutor da NF-e)
    identidade_cifrada TEXT NOT NULL,
    enviado_por        TEXT,
    enviado_em         TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Onde parou a busca de cada serviço: o último NSU lido, quando buscou, quando pode buscar de
-- novo (o governo pede 1 hora sem consultar quando não há documento novo) e o que entrou.
CREATE TABLE notas_governo (
    cliente_id     INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    servico        TEXT NOT NULL,           -- nfe | nfse
    ultimo_nsu     TEXT NOT NULL DEFAULT '0',
    max_nsu        TEXT,
    ultima_busca   TEXT,
    nao_antes_de   TEXT,                    -- limite do governo: nenhuma consulta antes disto
    proxima_busca  TEXT,                    -- a busca diária
    notas_total    INTEGER NOT NULL DEFAULT 0,
    notas_ultima   INTEGER NOT NULL DEFAULT 0,
    resumos_total  INTEGER NOT NULL DEFAULT 0,
    ultimo_erro    TEXT,
    falhas         INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (cliente_id, servico)
);

-- Resumo de NF-e recebida (resNFe): a SEFAZ só entrega o XML completo depois da manifestação do
-- destinatário. Fica aqui até a nota completa chegar.
CREATE TABLE notas_governo_resumos (
    id            INTEGER PRIMARY KEY,
    cliente_id    INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    chave         TEXT NOT NULL,
    emitente_doc  TEXT,
    emitente_nome TEXT,
    emissao       TEXT,
    valor         REAL,
    nsu           TEXT NOT NULL,
    recebido_em   TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, chave)
);
