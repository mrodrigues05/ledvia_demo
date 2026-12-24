-- Resumo dos títulos para a contabilidade em partidas dobradas: uma linha por
-- (tipo, categoria, conta bancária, mês de competência, mês de pagamento, situação).
-- O balancete sai daqui em milissegundos, mesmo com centenas de milhares de
-- títulos; o razão e o diário leem o detalhe só do período pedido.
-- Mantido por gatilhos, como o agregado_mensal; `dados::contabil::divergencias`
-- confere contra a soma direta.
CREATE TABLE agregado_contabil (
    cliente_id        INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
    tipo              TEXT NOT NULL,
    categoria_id      INTEGER NOT NULL,   -- 0 = sem categoria
    conta_bancaria_id INTEGER NOT NULL,   -- 0 = sem conta
    competencia       TEXT NOT NULL,      -- AAAA-MM
    pagamento         TEXT NOT NULL,      -- AAAA-MM; '' = sem data
    status            TEXT NOT NULL,
    centavos          INTEGER NOT NULL DEFAULT 0,  -- soma de ROUND(valor * 100)
    pagos             INTEGER NOT NULL DEFAULT 0,  -- soma de ROUND(COALESCE(valor_pago, valor) * 100)
    qtd               INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (cliente_id, tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status)
) WITHOUT ROWID;

INSERT INTO agregado_contabil (cliente_id, tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status, centavos, pagos, qtd)
SELECT cliente_id, tipo, COALESCE(categoria_id, 0), COALESCE(conta_bancaria_id, 0), substr(data_competencia, 1, 7),
       COALESCE(substr(data_pagamento, 1, 7), ''), status,
       SUM(CAST(ROUND(valor * 100) AS INTEGER)), SUM(CAST(ROUND(COALESCE(valor_pago, valor) * 100) AS INTEGER)), COUNT(*)
FROM lancamentos WHERE status <> 'cancelado'
GROUP BY 1, 2, 3, 4, 5, 6, 7;

CREATE TRIGGER tg_contabil_inserir AFTER INSERT ON lancamentos WHEN NEW.status <> 'cancelado'
BEGIN
    INSERT INTO agregado_contabil (cliente_id, tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status)
    SELECT NEW.cliente_id, NEW.tipo, COALESCE(NEW.categoria_id, 0), COALESCE(NEW.conta_bancaria_id, 0), substr(NEW.data_competencia, 1, 7),
           COALESCE(substr(NEW.data_pagamento, 1, 7), ''), NEW.status
    WHERE NOT EXISTS (SELECT 1 FROM agregado_contabil WHERE cliente_id = NEW.cliente_id AND tipo = NEW.tipo
        AND categoria_id = COALESCE(NEW.categoria_id, 0) AND conta_bancaria_id = COALESCE(NEW.conta_bancaria_id, 0)
        AND competencia = substr(NEW.data_competencia, 1, 7) AND pagamento = COALESCE(substr(NEW.data_pagamento, 1, 7), '') AND status = NEW.status);
    UPDATE agregado_contabil SET centavos = centavos + CAST(ROUND(NEW.valor * 100) AS INTEGER),
           pagos = pagos + CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER), qtd = qtd + 1
    WHERE cliente_id = NEW.cliente_id AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0)
      AND conta_bancaria_id = COALESCE(NEW.conta_bancaria_id, 0) AND competencia = substr(NEW.data_competencia, 1, 7)
      AND pagamento = COALESCE(substr(NEW.data_pagamento, 1, 7), '') AND status = NEW.status;
END;

CREATE TRIGGER tg_contabil_excluir AFTER DELETE ON lancamentos WHEN OLD.status <> 'cancelado'
BEGIN
    UPDATE agregado_contabil SET centavos = centavos - CAST(ROUND(OLD.valor * 100) AS INTEGER),
           pagos = pagos - CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER), qtd = qtd - 1
    WHERE cliente_id = OLD.cliente_id AND tipo = OLD.tipo AND categoria_id = COALESCE(OLD.categoria_id, 0)
      AND conta_bancaria_id = COALESCE(OLD.conta_bancaria_id, 0) AND competencia = substr(OLD.data_competencia, 1, 7)
      AND pagamento = COALESCE(substr(OLD.data_pagamento, 1, 7), '') AND status = OLD.status;
END;

CREATE TRIGGER tg_contabil_alterar
AFTER UPDATE OF cliente_id, tipo, categoria_id, conta_bancaria_id, data_competencia, data_pagamento, valor, valor_pago, status ON lancamentos
BEGIN
    UPDATE agregado_contabil SET centavos = centavos - CAST(ROUND(OLD.valor * 100) AS INTEGER),
           pagos = pagos - CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER), qtd = qtd - 1
    WHERE OLD.status <> 'cancelado'
      AND cliente_id = OLD.cliente_id AND tipo = OLD.tipo AND categoria_id = COALESCE(OLD.categoria_id, 0)
      AND conta_bancaria_id = COALESCE(OLD.conta_bancaria_id, 0) AND competencia = substr(OLD.data_competencia, 1, 7)
      AND pagamento = COALESCE(substr(OLD.data_pagamento, 1, 7), '') AND status = OLD.status;
    INSERT INTO agregado_contabil (cliente_id, tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status)
    SELECT NEW.cliente_id, NEW.tipo, COALESCE(NEW.categoria_id, 0), COALESCE(NEW.conta_bancaria_id, 0), substr(NEW.data_competencia, 1, 7),
           COALESCE(substr(NEW.data_pagamento, 1, 7), ''), NEW.status
    WHERE NEW.status <> 'cancelado' AND NOT EXISTS (SELECT 1 FROM agregado_contabil WHERE cliente_id = NEW.cliente_id AND tipo = NEW.tipo
        AND categoria_id = COALESCE(NEW.categoria_id, 0) AND conta_bancaria_id = COALESCE(NEW.conta_bancaria_id, 0)
        AND competencia = substr(NEW.data_competencia, 1, 7) AND pagamento = COALESCE(substr(NEW.data_pagamento, 1, 7), '') AND status = NEW.status);
    UPDATE agregado_contabil SET centavos = centavos + CAST(ROUND(NEW.valor * 100) AS INTEGER),
           pagos = pagos + CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER), qtd = qtd + 1
    WHERE NEW.status <> 'cancelado'
      AND cliente_id = NEW.cliente_id AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0)
      AND conta_bancaria_id = COALESCE(NEW.conta_bancaria_id, 0) AND competencia = substr(NEW.data_competencia, 1, 7)
      AND pagamento = COALESCE(substr(NEW.data_pagamento, 1, 7), '') AND status = NEW.status;
END;
