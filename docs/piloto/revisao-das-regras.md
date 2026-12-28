# Revisão das regras contábeis e fiscais (P7)

**Data:** 26/12/2026. **Revisado:** os 33 itens de [regras-para-validar.md](regras-para-validar.md).
**Esta revisão não substitui o contador responsável.** Ela diz onde olhar primeiro.

## Conclusão

**Não levar a cliente, por enquanto, os itens 7, 19, 20, 22, 23, 27, 32 e 33.** O resto pode ir para
a conferência do contador como está.

1. **O calendário mudou em 21/12/2026.** O STF homologou o acordo que adia a CBS para **1º/03/2027**.
   PIS e Cofins seguem em janeiro e fevereiro. O produto ainda diz que dezembro é o último mês. A
   decisão vale, mas o Plenário ainda vai julgá-la, sem data.
2. **Há erros no código que mudam R$.** O maior: a conta "Juros e encargos" entra na folha do fator R
   e pode trocar o Anexo V pelo III (R$ 43.740 por ano no exemplo).
3. **A decisão de março trata todo CNPJ como quem toma crédito.** Cliente do Simples que fica no DAS
   não toma. A recomendação pode inverter.
4. **As tabelas de 2026 do Simples conferem** com a soma da partilha e com a continuidade entre faixas.
   O que falta são as mudanças de **2027**: janela do RBT12, indústria no Anexo I e 6ª faixa.

**Como foi conferido.** Lemos o código e os testes; nada foi compilado nem executado em Rust. As contas
foram refeitas num script Python à parte. **Nenhum texto legal foi aberto na fonte oficial:** planalto.gov.br e
fazenda.mg.gov.br estão bloqueados neste ambiente. As normas vêm de resultados de busca, quase todos
secundários. Leia todo achado de norma como **"não confirmado na fonte oficial"**, mesmo quando o
link é oficial. "Quem pega" é o perfil atingido; não temos a contagem de clientes reais.

## Risco alto

| Regra | Achado | Fonte | Impacto em R$ (exemplo) | O que fazer |
|---|---|---|---|---|
| **27** e 33 | O código fixa dezembro/2026 como último mês de PIS/Cofins e põe a CBS em janeiro. Com o adiamento, PIS/Cofins vão até 28/02/2027. Também tira PIS/Cofins da separação do DAS já em janeiro. | [Migalhas](https://www.migalhas.com.br/quentes/471038/dino-pede-destaque-em-julgamento-sobre-reforma-tributaria), [Agência Brasil](https://agenciabrasil.ebc.com.br/justica/noticia/2026-12/dino-pede-destaque-e-stf-levara-reforma-tributaria-ao-plenario-fisico), [JOTA](https://www.jota.info/opiniao-e-analise/colunas/coluna-da-abdf/dialogos-da-reforma-tributaria-mais-prazo-mais-pontas-soltas) | Presumido, serviços de R$ 120.000/mês e compras de R$ 20.000: a tela prevê CBS de R$ 10.400 em janeiro; o devido segue R$ 4.380. São **R$ 6.020 por mês**, em 2 meses. Pega todo cliente do Presumido e do Real. | Erro 1. Trocar as datas fixas por parâmetro e avisar que o Plenário pode mudar. |
| **27** (retenção) | O checklist manda reduzir a retenção de 4,65% para 1% em janeiro. As fontes divergem: a IN RFB 2.356/2026 revoga a regra de 4,65% em 1º/01, mas PIS/Cofins continuam. | [Barbieri](https://www.barbieriadvogados.com/retencao-pis-cofins-janeiro-fevereiro-2027/), [Grupo Studio](https://grupostudio.com.br/noticia/retencao-de-pis-e-cofins-em-janeiro-o-que-se-sabe-ate-agora/) | Serviços de R$ 120.000/mês: **R$ 4.380 por mês** a menos retidos. Se a leitura estiver errada, quem paga responde pela retenção que faltou. | Não orientar cliente até sair ato da Receita. Pergunta 1. |
| **19, 20** (fator R) | `e_folha` reconhece a palavra "encargos". "Juros e encargos", nome que o próprio agente cria (regra 10), vira folha. | Código. Folha é salário, 13º, pró-labore, INSS patronal e FGTS: [SC Cosit 207/2026](https://www.normaslegais.com.br/legislacao/solucao-de-consulta-cosit-207-2026.htm) | RBT12 de R$ 600.000, folha de R$ 150.000 (25%) e juros de R$ 20.000: o fator vai a 28,33% e o DAS sai pelo Anexo III. Faltam **R$ 43.740 por ano**. Pega serviço sujeito ao fator R com juros no banco. | Erro 2. |
| **20** (pró-labore) | O destaque é "economia por ano", mas não desconta o IRPF do sócio. A premissa avisa; o número, não. | Código. Acima de R$ 7.350 por mês não há redução: [Contabilizei](https://www.contabilizei.com.br/contabilizei-responde/aliquota-do-imposto-de-renda-tabela-atualizada-2026/), [AASP](https://www.aasp.org.br/imposto-de-renda) | Um sócio já na faixa de 27,5% e no teto do INSS. RBT12 de R$ 1,2 mi e folha de R$ 120.000: a tela diz R$ 48.780, o ganho é **R$ 13.140**. RBT12 de R$ 3 mi e folha de R$ 300.000: a tela diz R$ 64.140, mas ele **perde R$ 24.960**. | Descontar o IRPF ou mostrar "antes do IRPF do sócio" junto do valor. Pergunta 4. |
| **22, 23** (comprador) | CNPJ, "ME" ou "EPP" no nome conta como quem toma crédito. Quem está no Simples sem optar pelo regime regular não toma. ME e EPP são justamente o porte de quem costuma estar no Simples. | LC 214/2025, art. 47, § 9º, I: [Migalhas](https://www.migalhas.com.br/depeso/463764/simples-nacional-e-ibs-cbs-impactos-para-fornecedor-e-cliente), [Fenacon](https://fenacon.org.br/reforma-tributaria/simples-nacional-e-ibs-cbs-impactos-para-fornecedor-e-cliente/) | Anexo I, RBT12 de R$ 1 mi, compras de R$ 600.000, 100% para CNPJ. A tela mostra crédito de R$ 45.951 no semestre e diz "avaliar". Se 70% desses clientes são do Simples, o crédito é R$ 13.785, menor que o custo de R$ 14.451: o certo é **ficar no DAS**. | Erro 3. Pega quase todo cliente que vende a empresas pequenas. |
| **33** (DAS a mais) | Sem o mês na descrição, a guia é comparada com a receita do mês do lançamento. Quem lança o DAS no mês do pagamento compara outubro com novembro. | Código | Cliente que **já separa** as receitas: outubro R$ 120.000, novembro R$ 100.000. A tela acusa **R$ 1.242,15** a recuperar que não existem. Repete em todo mês de queda. | Erro 4. É o pior tipo de erro: promessa de dinheiro ao cliente. |

## Risco médio

| Regra | Achado | Fonte | Impacto em R$ (exemplo) | O que fazer |
|---|---|---|---|---|
| **7** (venda de bem) | "Venda de ativo imobilizado" e "Outras receitas" caem em receita bruta. As linhas que as tratariam nunca são alcançadas. | Venda de imobilizado não é receita bruta: Res. CGSN 140, art. 2º, § 5º, I, em [Migalhas](https://www.migalhas.com.br/depeso/464163/novo-calculo-da-receita-bruta-apurada-no-simples-nacional) | Carro vendido por R$ 80.000, alíquota de 8,45%: DAS estimado **R$ 6.760** maior, e RBT12 inflado por 12 meses. | Erro 5. |
| **7** (juros) | "Juros de empréstimo" cai fora da DRE, porque "empréstimo" é testado antes de "juros". | Código | Juros de R$ 3.000 por mês: lucro **R$ 36.000 por ano** maior do que é. | Erro 6. |
| **19** (mês sem venda) | Mês com receita zero é tratado como início de atividade e o RBT12 é proporcionalizado. | A média × 12 é só para o início de atividade: [CGSN 190/2026](https://www.normaslegais.com.br/legislacao/Resolucao-cgsn-190-2026.htm), [e-Auditoria](https://www.e-auditoria.com.br/blog/como-calcular-simples-nacional/) | Empresa sazonal, 8 meses de R$ 100.000: RBT12 de R$ 1,2 mi em vez de R$ 800.000. **R$ 937,50 a mais por mês** de venda. | Erro 7. Precisa da data de abertura. |
| **19** (devolução) | A devolução não abate a receita do mês nem o RBT12. | Abate no mês em que ocorre: [Sefaz-SP, RC 17889/2018](https://legislacao.fazenda.sp.gov.br/Paginas/RC17889_2018.aspx) | Devolução de R$ 5.000 a 8,45%: **R$ 422,50** a mais. Pega comércio. | Erro 8. |
| **19, 20, 32** (RBT12 de 2027) | Pela nova regra, o RBT12 e a folha deixam de incluir o mês anterior: em janeiro/2027 valem dez/2025 a nov/2026. O código usa jan a dez/2026. | [CGSN 190/2026](https://www.reformatributaria.com/wp-content/uploads/2026/08/Resolucao-CGSN-no-190-de-4-de-agosto-de-2026-Resolucao-CGSN-no-190-de-4-de-agosto-de-2026-DOU-Imprensa-Nacional.pdf), [Conube](https://conube.com.br/blog/como-calcular-o-rbt12-aprenda-o-calculo-proporcional/) | Anexo III, R$ 60.000 por mês e dezembro de R$ 120.000: DAS de R$ 6.858,48 em vez de R$ 6.630. **R$ 228,48 no mês.** Pega todo cliente do Simples. | Erro 9. Pergunta 2: não achamos se o adiamento do STF alcança esta mudança. |
| **22, 25, 32** (indústria) | A partir de 2027, a indústria vai para o Anexo I; o II fica para produto que mantém IPI. O simulador de 2027 ainda usa o II. | LC 214/2025, art. 517: [texto do artigo](https://modeloinicial.com.br/lei/LCP-214-2025/lei-complementar-214/art-517) | RBT12 de R$ 1 mi: DAS de R$ 89.500 em vez de R$ 84.500. **R$ 5.000 por ano.** | Tabela por ano no motor. Pergunta 3. |
| **22** (6ª faixa) | A alíquota nominal da 6ª faixa cai 0,1 ponto em 2027 e a fatia da CBS muda. | [Mentor Fiscal](https://mentorfiscal.com.br/tabelas-simples-nacional-2027-2028/); uma fonte diverge no Anexo I | Anexo I, RBT12 de R$ 4 mi: **R$ 4.000 por ano**. Poucos clientes. | Conferir o Anexo XVIII da LC 214 antes de mudar. |
| **22, 23** (base) | A conta cobra 10,5% sobre a receita cheia. ICMS e ISS saem da base até 2032. Faltam as reduções: 30% para profissões regulamentadas e 60% para saúde e educação. | Base: [Jettax](https://www.jettax.com.br/blog/reforma-tributaria-o-icms-vai-compor-a-base-de-calculo-do-ibs-e-da-cbs/). Reduções: [CNB/SP](https://cnbsp.org.br/2025/01/27/artigo-reforma-tributaria-5-os-regimes-diferenciados-do-ibs-e-cbs-por-rosa-freitas/) | Engenharia com R$ 1 mi por ano: débito de R$ 105.000 em vez de **R$ 73.500**. Pode mudar a indicação. | Marcar a atividade no cadastro. Até lá, avisar no resultado desses clientes. |
| **27** (ICMS) | PIS/Cofins são calculados sobre a receita com ICMS. O ICMS sai da base e do crédito. | IN RFB 2.121/2022, art. 26, XII: [contabeis](https://www.contabeis.com.br/forum/tributos-estaduais-municipais/403703/exclusao-icms-na-base-de-calculo-pis-cofins/); Lei 14.592/2023: [Machado Meyer](https://www.machadomeyer.com.br/inteligencia-juridica/tributario/alteracoes-na-legislacao-de-pis-e-cofins) | ICMS de 18%. Real, receita de R$ 500.000 e compras de R$ 300.000: R$ 18.500 em vez de R$ 15.170, **R$ 3.330 a mais**. Presumido: **R$ 3.285 a mais**. | Pedir o ICMS do mês ou mostrar "sem excluir o ICMS". |
| **27** (estoque) | Falta um item: crédito presumido de CBS de 9,25% sobre o estoque da virada. Vale para o Presumido, entre outros. | LC 214/2025, art. 381: [Econet](https://blog.econeteditora.com.br/credito-presumido-cbs-estoques-2027/) | Loja com R$ 400.000 de estoque que dá direito: **R$ 37.000 de crédito** perdido sem inventário. | Incluir no checklist. A data (31/12 ou 28/02) está em aberto: fazer o inventário de 31/12 e guardar. |
| **2** (retenção) | Título recebido a menor vira "Descontos concedidos". Em serviço para empresa, a diferença costuma ser imposto retido, que é crédito. | Prática contábil; só achamos [fórum](https://www.contabeis.com.br/forum/contabilidade/177984/contabilizacao-de-tributos-retidos/) | Nota de R$ 100.000 com 4,65% + 1,5%: **R$ 6.150** viram despesa e o crédito some. Pega serviço no Presumido e no Real. | Separar a retenção antes do desconto. Pergunta 5. |
| **32** (serviço exportado) | Exportação de serviço não é reconhecida: nada sai do DAS. | LC 123, art. 18, § 14: [e-Auditoria](https://www.e-auditoria.com.br/blog/exportacao-de-servicos-tributacao/) | Anexo III, RBT12 de R$ 600.000, R$ 50.000 exportados: **R$ 2.592,48 por mês** pagos sem necessidade e não apontados. | Só com tomador no exterior e resultado lá fora. Perfil raro. |
| **19** (sublimite) | Acima de R$ 3,6 mi, a tela avisa, mas mostra só o DAS, sem ICMS e ISS. Acima de R$ 4,8 mi de RBT12, não calcula. | [Receita-RS](https://atendimento.receita.rs.gov.br/st-sublimite-do-simples-nacional-enquadramento-ou-desenquadramento): a saída do DAS é no mês seguinte ou no ano seguinte, conforme o excesso | Depende do Estado e do Município; não estimamos. Poucos clientes, valores altos. | Escrever "sem ICMS e ISS" junto do valor. |

## Risco baixo

| Regra | Achado | O que fazer |
|---|---|---|
| **1** | Salários, impostos e pró-labore a pagar ficam em "Fornecedores". O total do passivo não muda; a leitura do balancete, sim. | Pergunta 6. |
| **4** | Aplicação e resgate são ativo, mas caem numa transitória do passivo. R$ 50.000 aplicados aparecem como passivo negativo. | Transitória também no ativo. |
| **7** | Palavra curta engana: "Manutenção **das** máquinas" e "**Pis**o" viram dedução da receita, porque "das" e "pis" casam com o início de qualquer palavra. | Exigir a palavra inteira. Caso junto do Erro 6. |
| **10** | "Cesta básica" vira tarifa bancária e "**mora**dia" vira juros. A equipe aprova antes. | Exigir a palavra inteira. |
| **13** | Provisão pela mediana é estimativa simples, sem ler contrato nem reajuste. | O contador confirma. |
| **16, 17** | Feriados nacionais conferem com a lista do código, inclusive 20/11. Os prazos são costume do escritório, não lei. | Virar configuração. |
| **24** | O código aceita alguns CFOPs a mais do que o texto dizia. | **Texto corrigido.** |
| **32** | Bebida fria com CST 06: há solução de consulta que inclui o Simples ([SC 7.010/2018](https://www.normasbrasil.com.br/norma/solucao-de-consulta-7-regiao-fiscal-7010-2018_366658.html)), mas fóruns divergem. | Ler também a SC Cosit 115/2020. |
| **33** | A Receita não aceita pedido sobre os 4 últimos meses de apuração, e os 5 anos contam do pagamento ([manual](https://www8.receita.fazenda.gov.br/SimplesNacional/Arquivos/manual/MANUAL_RESTITUICAO.pdf)). | Avisar na tela. |

## O que conferiu

| Regras | Código faz o que o texto diz? | Norma |
|---|---|---|
| 3, 5, 6, 9, 11, 12, 14, 15 | Sim, pela leitura. | Critério do escritório; nada contrário encontrado. |
| 8, 21, 26, 28 | 8 e 21: sim, com texto completado no 21. 26 e 28: leitura parcial. | Não há norma. O 28 só se confirma na primeira importação no Domínio. |
| 18 | **Não totalmente:** com uma pessoa só na equipe, a mesma pessoa prepara e revisa. | Texto corrigido. |
| 22, 23: CBS e janela | Sim. | Referência de 10,5% ([Resolução 61/2026](https://www.mattosfilho.com.br/unico/aliquota-cbs-2027-aprovada-senado/)) e janela de 1º a 31/03/2027 com efeito em julho ([Bling](https://ajuda.bling.com.br/hc/pt-br/articles/43018283284375-Escolha-do-regime-h%C3%ADbrido-no-Simples-Nacional-para-2027)). |
| 24, 25, 29, 31 | Sim, com o ajuste de CFOPs. 29 e 31: lidos por partes; não refizemos o teste com os XML. | CFOPs conferidos só pelo código, sem abrir a tabela oficial. |
| 30 | Sim: o cálculo usa ASCII − 48 e módulo 11. | Não pesquisado. |

## Erros no código, com caso de teste

**Corrigidos em 26/12/2026, com o teste antes:** 2, 3, 4, 5, 6 e 8, as palavras curtas das regras 7 e 10, e a
ressalva do IRPF na regra 20. **Corrigidos em 28/12/2026:** 7, quando a base mostra
venda antes dos 12 meses (sem essa prova, a tela avisa que a conta supõe início de atividade), e 9, pela Resolução CGSN
190/2026, lida só em resumo de busca. A pergunta 2 ao contador continua valendo. As linhas e os valores "hoje" abaixo são de antes da correção.

O que ficou diferente do proposto:

- **Palavra inteira não bastava.** "Manutenção das máquinas" tem a palavra "das" inteira, e "Cesta básica", a palavra
  "cesta". "DAS" só vale como guia pela posição no nome ("DAS 10/2026", "Guia DAS"), e a cesta básica ficou de fora.
- **Comprador:** só a S.A. conta como quem toma crédito. Falta guardar, por cliente, o regime de cada comprador.
- **Categorias já gravadas** são refeitas uma vez (migração 0058). As que uma pessoa escolheu e as de planilha revisada
  na importação ficam como estão: vale procurar nelas "Venda de ativo" e "Juros de empréstimo".
- **Devolução que só está na nota** abate o mês na conta separada, mas não o RBT12, que vem dos lançamentos.

1. **Datas da transição.** *(Corrigido em 26/12/2026.)* `motor/src/transicao.rs:17` (`ULTIMA_COMPETENCIA = "2026-12"`) e
   `motor/src/segregacao.rs:31` (`FIM_PIS_COFINS = "2027-01"`).
   *Teste:* `aplica("2026-12", Some("lucro_real"))` → `false`; `aplica("2027-02", Some("lucro_real"))` →
   `true`. Na separação, revenda com CST 04 em "2027-01" e em "2027-02" ainda tira PIS e Cofins; em
   "2027-03", não. Esperar a resposta do contador sobre a retenção.
2. **Juros contados como folha.** *(corrigido)* `motor/src/simples.rs:180` (trecho `" encargos"`), usado em
   `dados/src/simples.rs:73` e `motor/src/livro.rs:520`.
   *Teste:* `e_folha("Juros e encargos")` → `false` (hoje `true`); `e_folha("Encargos sociais")` → `true`.
   RBT12 de R$ 600.000, salários de R$ 150.000 e "Juros e encargos" de R$ 20.000 → fator R de 0,25 e Anexo V
   (hoje 0,2833 e Anexo III). *Efeito colateral:* alta de juros nunca aparece na regra 21
   (`dados/src/oportunidades.rs:90`).
3. **Comprador do Simples como quem toma crédito.** *(corrigido)* `motor/src/reforma.rs:224` (todo CNPJ) e `:238` ("me",
   "epp"). *Teste:* `comprador(Some("Padaria Sol ME"), None)` → `Desconhecido` (hoje `Empresa`). CNPJ sem
   regime conhecido → `Desconhecido`, o que leva a decisão a "confirmar as vendas". CNPJ informado como
   Simples sem opção → `SemCredito`.
4. **Guia comparada com o mês errado.** *(corrigido)* `dados/src/segregacao.rs:71` usa o mês do lançamento quando a
   descrição não traz o mês. *Teste:* Anexo I, RBT12 de R$ 1.000.000 nos dois meses, 30% da venda com ST e
   monofásico. Outubro R$ 120.000 (DAS separado de R$ 8.649,42), novembro R$ 100.000 (separado de
   R$ 7.207,85). Guia de R$ 8.649,42 lançada em 20/11 como "DAS - Simples Nacional" → a recuperar **0**, situação
   "a conferir" (hoje R$ 1.242,15, "pago_a_mais").
5. **Venda de bem como receita bruta.** *(corrigido)* `motor/src/classificar.rs`, em `classificar`: o teste de "venda" e
   "receita" vem antes do teste de "outras receitas" e "venda de ativo".
   *Teste:* `classificar("Venda de ativo imobilizado", "receita")` e `classificar("Outras receitas", "receita")`
   → `outras_receitas` (hoje `receita_bruta`).
6. **Juros de empréstimo fora da DRE.** *(corrigido)* Mesma função: a lista de "nao_operacional" é testada antes de "juros".
   *Teste:* `classificar("Juros de empréstimo", "despesa")` → `despesas_financeiras` (hoje `nao_operacional`).
   `classificar("Manutenção das máquinas", "despesa")` → `despesas_operacionais` (hoje `deducoes`).
   `classificar("Empréstimo bancário", "despesa")` continua `nao_operacional`.
7. **Mês sem venda como início de atividade.** *(corrigido em 28/12/2026)* `motor/src/simples.rs:268` conta só os meses com receita, e a
   linha 274 anualiza. *Teste:* empresa aberta há 10 anos, 8 meses de R$ 100.000 e 4 de zero, Anexo I,
   receita do mês de R$ 100.000 → RBT12 de R$ 800.000 e DAS de **R$ 7.887,50** (hoje R$ 1.200.000 e R$ 8.825,00).
8. **Devolução não abatida.** *(corrigido)* `dados/src/simples.rs:54` soma só `receita_bruta`; em
   `motor/src/segregacao.rs:246`, o que a devolução tirou das notas volta como "receita sem nota".
   *Teste:* RBT12 de R$ 1.000.000, venda de R$ 100.000 e devolução de R$ 5.000 no mês, Anexo I → DAS de
   **R$ 8.027,50** (hoje R$ 8.450,00).
9. **Janela do RBT12 em 2027.** *(corrigido em 28/12/2026)* `motor/src/simples.rs:235` (`janela_12m`). *Teste:* `janela_12m("2026-12")` →
   ("2025-12", "2026-11"), como hoje; `janela_12m("2027-01")` → ("2025-12", "2026-11") (hoje "2026-01" a
   "2026-12"). Só mudar depois da pergunta 2. A mesma função serve a reforma (`dados/src/reforma.rs`).

## Perguntas para o contador responsável

Prontas para enviar:

1. Em janeiro e fevereiro de 2027, vocês vão continuar retendo os 4,65% (PIS, Cofins e CSLL) nas notas
   de serviço, ou só 1% de CSLL?
2. No DAS de janeiro de 2027, quais 12 meses vocês vão somar: dezembro de 2025 a novembro de 2026, ou
   janeiro a dezembro de 2026?
3. Dos seus clientes que fabricam, quais ainda terão produto com IPI em 2027? Os outros passam para a
   tabela do comércio (Anexo I)?
4. Quando vocês sugerem aumentar o pró-labore para baixar o Simples, como descontam o imposto de renda do
   sócio?
5. Quando o cliente recebe uma nota já com imposto retido, em que conta vocês lançam a diferença?
6. Vocês separam no balancete salários, impostos e fornecedores a pagar, ou aceitam tudo numa conta só?
7. A guia do Simples de outubro, paga em novembro, entra na contabilidade em outubro ou em novembro?
8. Vocês sabem quais compradores dos seus clientes estão no Simples? Se não, dá para perguntar a eles
   antes de março?

## Textos corrigidos na lista de regras

Só onde o texto não batia com o código: itens **7** (ordem das palavras), **18** (equipe de uma pessoa),
**19** (meses sem receita), **21** (condições da despesa acima do padrão), **23** (comprador do Simples),
**24** (CFOPs a mais), **32** (serviço exportado) e **33** (mês da guia). As regras continuam as mesmas.
