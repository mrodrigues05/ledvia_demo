-- Fechamento com revisão: a IA e o motor geram um RASCUNHO; o contador revisa
-- e congela. O fechamento revisado é o número oficial do mês: o FP&A passa a
-- usar a DRE dele como "realizado" e o cliente final só vê fechamentos revisados.
ALTER TABLE fechamentos ADD COLUMN status TEXT NOT NULL DEFAULT 'rascunho' CHECK (status IN ('rascunho', 'revisado'));
ALTER TABLE fechamentos ADD COLUMN revisado_por TEXT;
ALTER TABLE fechamentos ADD COLUMN revisado_em TEXT;
ALTER TABLE fechamentos ADD COLUMN nota_revisao TEXT;
