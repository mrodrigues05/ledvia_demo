-- Juros e descontos da liquidação título a título (demanda M5). O resumo somava, na mesma
-- linha, títulos pagos a mais e a menos: o balancete via só o líquido (juros − descontos).
-- Agora a linha guarda também a soma dos títulos pagos a menos; a contabilidade separa os dois.
ALTER TABLE agregado_contabil ADD COLUMN centavos_menos INTEGER NOT NULL DEFAULT 0; -- ROUND(valor * 100) dos pagos a menos
ALTER TABLE agregado_contabil ADD COLUMN pagos_menos INTEGER NOT NULL DEFAULT 0;    -- ROUND(COALESCE(valor_pago, valor) * 100) deles

UPDATE agregado_contabil SET (centavos_menos, pagos_menos) = (
    SELECT COALESCE(SUM(CAST(ROUND(l.valor * 100) AS INTEGER)), 0), COALESCE(SUM(CAST(ROUND(l.valor_pago * 100) AS INTEGER)), 0)
    FROM lancamentos l
    WHERE l.cliente_id = agregado_contabil.cliente_id AND l.tipo = agregado_contabil.tipo AND l.status = agregado_contabil.status
      AND COALESCE(l.categoria_id, 0) = agregado_contabil.categoria_id AND COALESCE(l.conta_bancaria_id, 0) = agregado_contabil.conta_bancaria_id
      AND substr(l.data_competencia, 1, 7) = agregado_contabil.competencia AND COALESCE(substr(l.data_pagamento, 1, 7), '') = agregado_contabil.pagamento
      AND CAST(ROUND(COALESCE(l.valor_pago, l.valor) * 100) AS INTEGER) < CAST(ROUND(l.valor * 100) AS INTEGER));

DROP TRIGGER tg_contabil_inserir;
DROP TRIGGER tg_contabil_excluir;
DROP TRIGGER tg_contabil_alterar;

CREATE TRIGGER tg_contabil_inserir AFTER INSERT ON lancamentos WHEN NEW.status <> 'cancelado'
BEGIN
    INSERT INTO agregado_contabil (cliente_id, tipo, categoria_id, conta_bancaria_id, competencia, pagamento, status)
    SELECT NEW.cliente_id, NEW.tipo, COALESCE(NEW.categoria_id, 0), COALESCE(NEW.conta_bancaria_id, 0), substr(NEW.data_competencia, 1, 7),
           COALESCE(substr(NEW.data_pagamento, 1, 7), ''), NEW.status
    WHERE NOT EXISTS (SELECT 1 FROM agregado_contabil WHERE cliente_id = NEW.cliente_id AND tipo = NEW.tipo
        AND categoria_id = COALESCE(NEW.categoria_id, 0) AND conta_bancaria_id = COALESCE(NEW.conta_bancaria_id, 0)
        AND competencia = substr(NEW.data_competencia, 1, 7) AND pagamento = COALESCE(substr(NEW.data_pagamento, 1, 7), '') AND status = NEW.status);
    UPDATE agregado_contabil SET centavos = centavos + CAST(ROUND(NEW.valor * 100) AS INTEGER),
           pagos = pagos + CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER), qtd = qtd + 1,
           centavos_menos = centavos_menos + (CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER) < CAST(ROUND(NEW.valor * 100) AS INTEGER)) * CAST(ROUND(NEW.valor * 100) AS INTEGER),
           pagos_menos = pagos_menos + (CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER) < CAST(ROUND(NEW.valor * 100) AS INTEGER)) * CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER)
    WHERE cliente_id = NEW.cliente_id AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0)
      AND conta_bancaria_id = COALESCE(NEW.conta_bancaria_id, 0) AND competencia = substr(NEW.data_competencia, 1, 7)
      AND pagamento = COALESCE(substr(NEW.data_pagamento, 1, 7), '') AND status = NEW.status;
END;

CREATE TRIGGER tg_contabil_excluir AFTER DELETE ON lancamentos WHEN OLD.status <> 'cancelado'
BEGIN
    UPDATE agregado_contabil SET centavos = centavos - CAST(ROUND(OLD.valor * 100) AS INTEGER),
           pagos = pagos - CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER), qtd = qtd - 1,
           centavos_menos = centavos_menos - (CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER) < CAST(ROUND(OLD.valor * 100) AS INTEGER)) * CAST(ROUND(OLD.valor * 100) AS INTEGER),
           pagos_menos = pagos_menos - (CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER) < CAST(ROUND(OLD.valor * 100) AS INTEGER)) * CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER)
    WHERE cliente_id = OLD.cliente_id AND tipo = OLD.tipo AND categoria_id = COALESCE(OLD.categoria_id, 0)
      AND conta_bancaria_id = COALESCE(OLD.conta_bancaria_id, 0) AND competencia = substr(OLD.data_competencia, 1, 7)
      AND pagamento = COALESCE(substr(OLD.data_pagamento, 1, 7), '') AND status = OLD.status;
END;

CREATE TRIGGER tg_contabil_alterar
AFTER UPDATE OF cliente_id, tipo, categoria_id, conta_bancaria_id, data_competencia, data_pagamento, valor, valor_pago, status ON lancamentos
BEGIN
    UPDATE agregado_contabil SET centavos = centavos - CAST(ROUND(OLD.valor * 100) AS INTEGER),
           pagos = pagos - CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER), qtd = qtd - 1,
           centavos_menos = centavos_menos - (CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER) < CAST(ROUND(OLD.valor * 100) AS INTEGER)) * CAST(ROUND(OLD.valor * 100) AS INTEGER),
           pagos_menos = pagos_menos - (CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER) < CAST(ROUND(OLD.valor * 100) AS INTEGER)) * CAST(ROUND(COALESCE(OLD.valor_pago, OLD.valor) * 100) AS INTEGER)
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
           pagos = pagos + CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER), qtd = qtd + 1,
           centavos_menos = centavos_menos + (CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER) < CAST(ROUND(NEW.valor * 100) AS INTEGER)) * CAST(ROUND(NEW.valor * 100) AS INTEGER),
           pagos_menos = pagos_menos + (CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER) < CAST(ROUND(NEW.valor * 100) AS INTEGER)) * CAST(ROUND(COALESCE(NEW.valor_pago, NEW.valor) * 100) AS INTEGER)
    WHERE NEW.status <> 'cancelado'
      AND cliente_id = NEW.cliente_id AND tipo = NEW.tipo AND categoria_id = COALESCE(NEW.categoria_id, 0)
      AND conta_bancaria_id = COALESCE(NEW.conta_bancaria_id, 0) AND competencia = substr(NEW.data_competencia, 1, 7)
      AND pagamento = COALESCE(substr(NEW.data_pagamento, 1, 7), '') AND status = NEW.status;
END;
