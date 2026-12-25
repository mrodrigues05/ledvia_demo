-- Itens da transição da reforma (dezembro de 2026, último mês de PIS/Cofins):
-- criados pelo código para clientes do Lucro Presumido e do Real, um por chave.
ALTER TABLE checklist_itens ADD COLUMN transicao TEXT;
CREATE UNIQUE INDEX ux_checklist_item_transicao ON checklist_itens (cliente_id, competencia, transicao) WHERE transicao IS NOT NULL;
