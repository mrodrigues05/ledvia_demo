-- Notas fiscais lidas item a item: o que é venda e o que é compra sai do CFOP (remessa,
-- transferência e bonificação não são receita), a devolução abate, e o cancelamento que chega
-- em arquivo separado vale em qualquer ordem de envio.

-- Venda e compra líquidas da nota para o cliente, em centavos (devolução = negativo).
-- NULL: a fonte não informa os itens (nota vinda da API de um ERP); vale o total da nota.
ALTER TABLE notas_fiscais ADD COLUMN venda_centavos INTEGER;
ALTER TABLE notas_fiscais ADD COLUMN compra_centavos INTEGER;

-- situacao passa a ter também: substituida | homologacao | nao_autorizada | de_terceiros | sem_valor.

-- Itens de venda, juntos por classificação fiscal (uma linha por combinação na nota).
CREATE TABLE notas_itens (
    id          INTEGER PRIMARY KEY,
    nota_id     INTEGER NOT NULL REFERENCES notas_fiscais(id) ON DELETE CASCADE,
    cliente_id  INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    cfop        TEXT,
    ncm         TEXT,
    icms        TEXT,                       -- CSOSN (Simples) ou CST do ICMS
    pis         TEXT,                       -- CST do PIS
    servico     TEXT,                       -- item da lista de serviços ou código nacional (NFS-e)
    iss_retido  INTEGER NOT NULL DEFAULT 0,
    centavos    INTEGER NOT NULL            -- valor da venda; devolução = negativo
);
CREATE INDEX ix_nota_itens_nota ON notas_itens(nota_id);
CREATE INDEX ix_nota_itens_cliente ON notas_itens(cliente_id);

-- Cancelamentos e substituições recebidos, mesmo antes da nota.
CREATE TABLE notas_canceladas (
    id          INTEGER PRIMARY KEY,
    cliente_id  INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    fonte_id    INTEGER REFERENCES fontes(id) ON DELETE CASCADE,
    nota        TEXT NOT NULL,              -- id_externo da nota (a chave de acesso, na NF-e)
    motivo      TEXT NOT NULL,              -- cancelada | substituida
    recebido_em TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (cliente_id, nota)
);

CREATE INDEX ix_nf_chave ON notas_fiscais(cliente_id, chave);

-- Uma linha por nota que vale: autorizada e sem repetir a mesma chave vinda de duas fontes
-- (o XML, que tem os itens, prevalece sobre a API; se uma cópia diz cancelada, está cancelada).
CREATE VIEW vw_notas_validas AS
SELECT n.id, n.cliente_id, n.chave, n.numero, n.serie, n.modelo, n.data_emissao, n.valor_total, n.valor_impostos, n.contraparte_id, n.fonte_id,
       COALESCE(n.venda_centavos,  CASE WHEN n.tipo = 'saida'   THEN CAST(ROUND(n.valor_total * 100) AS INTEGER) ELSE 0 END) AS venda_centavos,
       COALESCE(n.compra_centavos, CASE WHEN n.tipo = 'entrada' THEN CAST(ROUND(n.valor_total * 100) AS INTEGER) ELSE 0 END) AS compra_centavos
FROM notas_fiscais n
WHERE COALESCE(n.situacao, 'autorizada') = 'autorizada'
  AND NOT EXISTS (
      SELECT 1 FROM notas_fiscais o
      WHERE o.cliente_id = n.cliente_id AND o.chave = n.chave AND o.id <> n.id
        AND (o.situacao IN ('cancelada', 'substituida')
             OR (COALESCE(o.situacao, 'autorizada') = 'autorizada'
                 AND ((o.venda_centavos IS NOT NULL) > (n.venda_centavos IS NOT NULL)
                      OR ((o.venda_centavos IS NOT NULL) = (n.venda_centavos IS NOT NULL) AND o.id < n.id)))));
