-- O início da CBS passou de 1º/01 para 1º/03/2027 (acordo homologado no STF em 21/12/2026; falta
-- o Plenário). Os itens da transição criados no fechamento de dezembro de 2026 mandavam encerrar
-- PIS/Cofins no mês errado; o código agora os cria em motor/src/transicao.rs::ULTIMA_COMPETENCIA.
--
-- Item que ninguém mexeu: sai (volta sozinho no fechamento certo).
DELETE FROM checklist_itens
 WHERE competencia = '2026-12' AND transicao IS NOT NULL
   AND status = 'pendente' AND nota IS NULL AND responsavel_id IS NULL;

-- Item marcado, anotado ou com responsável: fica, com situação, nota, responsável e quem concluiu
-- como estavam. Só o texto errado é trocado.
UPDATE checklist_itens SET
  titulo = CASE transicao
    WHEN 'ultimo_pis_cofins' THEN 'Apurar o PIS/Cofins de dezembro de 2026 (não é mais o último)'
    WHEN 'saldo_credor'      THEN 'Data mudou: saldo credor de PIS/Cofins fica para fevereiro de 2027'
    WHEN 'retencao_servicos' THEN 'Data mudou: conferir a retenção nas notas de serviço de janeiro'
    WHEN 'cbs_janeiro'       THEN 'Data mudou: a CBS começa em março de 2027'
    ELSE titulo END,
  descricao = CASE transicao
    WHEN 'ultimo_pis_cofins' THEN 'Dezembro é um mês comum de PIS e Cofins: os dois seguem até 28/02/2027.'
    WHEN 'saldo_credor'      THEN 'PIS e Cofins seguem até 28/02/2027, e o saldo continua abatendo o que for devido em janeiro e fevereiro. O levantamento volta no fechamento de fevereiro.'
    WHEN 'retencao_servicos' THEN 'PIS e Cofins seguem até 28/02/2027, e as fontes divergem sobre a retenção de 4,65% em janeiro e fevereiro. Não reduzir por conta própria: confirmar com o contador. Se o emissor de notas já foi mudado ou os clientes já foram avisados, rever.'
    WHEN 'cbs_janeiro'       THEN 'A cobrança da CBS e das novas alíquotas do IBS passou para 1º/03/2027. Se preços ou emissor de notas já foram ajustados para janeiro, rever com o cliente. A preparação volta no fechamento de fevereiro.'
    ELSE descricao END
    || ' A data vem do acordo homologado no STF em 21/12/2026 e do comunicado da Receita Federal e do Comitê Gestor do IBS de 23/12/2026; falta o Plenário do STF confirmar, e ainda pode mudar.',
  -- o que ficou para fevereiro não pode aparecer atrasado em janeiro (1º e 4º dia útil de março)
  prazo = CASE
    WHEN status <> 'pendente' THEN prazo
    WHEN transicao = 'saldo_credor' THEN '2027-03-04'
    WHEN transicao = 'cbs_janeiro' THEN '2027-03-01'
    ELSE prazo END
 WHERE competencia = '2026-12' AND transicao IN ('ultimo_pis_cofins', 'saldo_credor', 'retencao_servicos', 'cbs_janeiro');
