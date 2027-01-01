# Regras para o contador validar

**Para quem:** o contador responsável do escritório do piloto. **Quando:** na primeira ou na
segunda semana, antes de qualquer fechamento ir a um cliente.

A Ledvia faz todas as contas em código; a IA só escreve o texto. As regras abaixo são as que o
código aplica hoje, escritas a partir de um escritório típico. Nenhuma vale como escrituração
oficial antes desta conferência. Para cada uma, marque **OK** ou escreva **como o escritório
faz**. Toda regra ajustada vira um teste automático antes de mudar no código.

O número entre parênteses diz onde a regra está no código, para quem for corrigir.

## Base contábil (partidas dobradas geradas dos títulos)

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 1 | Receita na competência: **D Clientes / C conta de resultado**; no recebimento: **D Banco / C Clientes**. Despesa: **D resultado / C Fornecedores** e, no pagamento, **D Fornecedores / C Banco**. (`motor/src/contabil.rs`) | |
| 2 | Recebido ou pago **a mais** que o título: a diferença vai para Juros e acréscimos recebidos / Juros e multas pagos. **A menos**: Descontos concedidos / Descontos obtidos. | |
| 3 | Lançamento sem categoria entra em **Receitas a classificar** ou **Despesas a classificar** e trava o item "Balancete fecha" do checklist. | |
| 4 | Categoria fora da DRE (transferência, aporte, empréstimo, resgate, aplicação) vai para uma **conta transitória do passivo** até o contador dizer a conta certa. | |
| 5 | Saldo inicial de cada conta bancária: **D Banco / C Saldos de abertura**. | |
| 6 | Exercício = ano civil. As contas de resultado zeram em janeiro e o resultado dos anos anteriores fica em **Lucros ou prejuízos acumulados**. | |
| 7 | Cada categoria do cliente vira uma conta analítica dentro do grupo da DRE dela. O grupo é sugerido por palavras do nome (ex.: "tarifa", "juros", "IOF" → despesas financeiras; "CMV", "insumo", "compra" → custos; "Simples", "DAS", "ISS", "ICMS" → deduções; as palavras são testadas em ordem e vale a primeira que casar). **Venda de ativo ou imobilizado** e **outras receitas** não são receita bruta: ficam em Outras receitas e não entram no DAS nem no RBT12. **Juros de empréstimo** são despesa financeira; o empréstimo e a "parcela com juros" ficam fora da DRE até o contador separar. Siglas (DAS, PIS, ISS, IPI, IOF) só valem como palavra inteira: "Manutenção das máquinas" é despesa operacional. Quando a regra muda, as contas que o código classificou são refeitas e **a classificação manual do contador sempre prevalece**. **Estorno** (despesa lançada em conta de receita, ou receita em conta de despesa) abate a linha da conta na DRE, sem mudar de linha. **Exceção, a devolução lançada em Vendas** (despesa numa conta com nome de venda: "Vendas", "Vendas de mercadorias", "Receita de vendas"; sem imposto, comissão, frete, taxa ou custo no nome) vai sozinha para as **deduções**, como a venda cancelada: venda de 1.000 e devolução de 100 em Vendas = receita bruta de 1.000, deduções de 100 e receita líquida de **900**. O DAS ainda não abate essa devolução (pergunta do item 44). Vale na tela, no Excel, no PDF, no texto, no recibo, no planejamento e no balancete. Os totais "Receita do mês" e "Despesa do mês" continuam somando por tipo (1.000 e 100), e o DAS estimado só abate a devolução lançada em conta de dedução (item 19). Mês aprovado antes desta regra fica como foi aprovado. **Contas de mesmo nome** nos dois lados (Juros recebidos e Juros pagos) têm cada uma o seu grupo. (`motor/src/classificar.rs`) **De 01/2027** a receita bruta do Simples muda (Res. CGSN 190/2026, lida só em resumo: juros que não sejam de mora entram e a receita conta no faturamento) e a conta ainda não muda: **confirmar** se a venda de imobilizado e os juros recebidos seguem fora do DAS. | |

## Extrato e conciliação

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 8 | Sugestão de par extrato × lançamento por pontos (0 a 100): valor exato **50** (diferença até 1%: 30; até 5%: 10); data a até 3 dias **30** (até 10 dias: 20; até 30: 5); nome da contraparte na descrição do extrato **20**. Só aparece a partir de **50 pontos**, e a equipe confirma. (`dados/src/higiene.rs`) | |
| 9 | **Transferência entre contas:** crédito numa conta e débito do mesmo valor noutra, a até 3 dias, não é receita nem despesa; o agente avisa e não propõe ajuste. (`dados/src/ajustes.rs`) | |
| 10 | Palavras do extrato → categoria, quando o cliente não tem histórico parecido: "tarifa", "pacote serv", "cesta" (do banco, não a básica nem a de Natal), "manutenção conta", "anuidade" → **Tarifas bancárias**; "IOF" → **IOF**; "juros", "encargo" (menos os sociais), "mora" (palavra inteira) → **Juros e encargos**; "rendimento", "remuneração", "rentab" → **Rendimentos de aplicações**. Sem categoria possível, o agente não propõe. | |
| 11 | **Duplicidade entre fontes:** mesmo tipo, mesmo valor em centavos e datas a até **3 dias**, vindos de fontes diferentes (ex.: ERP e planilha) = par suspeito. Nada sai da DRE sozinho: o contador decide qual lado vale. (`dados/src/duplicidades.rs`) | |
| 12 | A conta bancária do extrato OFX vira a mesma conta do ERP quando **pelo menos 3** movimentos conciliados e **80% ou mais** deles caem nela; os ajustes vão para a conta do livro. (`dados/src/contabil.rs`) | |

## Ajustes do fechamento (o agente propõe, a equipe aprova)

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 13 | **Provisão:** despesa da mesma contraparte nos **3 meses anteriores** que não veio no mês é provisionada pela **mediana dos 3 meses**. Quando a despesa real chega, o agente propõe estornar a provisão. | |
| 14 | Movimento do extrato sem lançamento (tarifa, IOF, rendimento) vira lançamento **quitado e já conciliado**, com a categoria do histórico do próprio cliente (descrições parecidas) ou da regra 10. | |
| 15 | Nenhum ajuste entra sem aprovação; todo ajuste aprovado guarda quem aprovou e pode ser desfeito. Mês com fechamento revisado não recebe ajuste: é preciso reabrir. | |

## Checklist, prazos e papéis de trabalho

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 16 | **Dia útil:** segunda a sexta, menos feriados nacionais (e Sexta-feira Santa). Carnaval e Corpus Christi contam como dia útil; feriados estaduais e municipais não entram. (`motor/src/calendario.rs`) | |
| 17 | Prazos das conferências automáticas, em dia útil do mês seguinte: fontes em dia **1º**; duplicidades e categorias **2º**; plano de contas, conciliação e qualidade dos dados **3º**; balancete, papéis e pendências com o cliente **4º**; fechamento gerado e revisado **5º**. Itens manuais do modelo: folha e encargos **3º**, guias de impostos **4º**, provisões (férias, 13º, depreciação) **4º**. O sócio edita o modelo. (`dados/src/checklist.rs`) As conferências de duplicidade e de qualidade contam só o que é **do mês** (par com ao menos um lado no mês); saldo de extrato e datas impossíveis valem para todos. | |
| 18 | **Papel de trabalho:** saldo contábil = saldo do documento + itens de conciliação + diferença não explicada. Documento automático para bancos (extrato) e para Clientes e Fornecedores (títulos em aberto); nas demais contas a equipe informa. **Preparado e revisado por pessoas diferentes** (se a equipe do cliente tem uma pessoa só, ela mesma pode revisar); se um número muda depois da assinatura, o papel volta a pedir assinatura. (`dados/src/papeis.rs`) | |

## Impostos e oportunidades (estimativas para planejar, não apuração)

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 19 | **DAS estimado:** tabelas da LC 123/2006 com a LC 155/2016; alíquota efetiva = (RBT12 × nominal − parcela a deduzir) ÷ RBT12, sem arredondar no meio: só o DAS final vai ao centavo, meio centavo para cima. **Fator R** ≥ 28% leva as atividades do Anexo V para o III; ele é cortado em duas casas, sem arredondar (27,99% é 27%: Anexo V). No primeiro mês usa folha e receita do próprio mês; folha sem receita = 0,28; receita sem folha (ou nenhuma das duas) = 0,01. Folha = categorias com salário, ordenado, folha, pró-labore, INSS, FGTS, férias, 13º e encargos **sociais**, trabalhistas ou de pessoal (ou só "Encargos"); nome com juros ou multa e encargos financeiros não são folha. **RBT12:** soma dos 12 meses anteriores. Com mês sem receita, é a soma se a base mostra venda no começo desses 12 meses ou antes; sem essa prova, média dos meses com receita × 12, e o resultado avisa e pede a data de abertura. **Com a data de abertura no cadastro** (nova, a validar), o 1º ano de atividade usa a média de **todos** os meses desde a abertura, com ou sem venda, × 12 (LC 123, art. 18, §§ 1º-2º); aberta antes dos 12 meses, é a soma; venda antes da data conta desde a venda. **Pergunta ao contador:** o mês da abertura conta como mês inteiro, mesmo aberta no fim do mês? **De 01/2027 em diante** (Res. CGSN 190/2026), RBT12 e folha usam os 12 meses anteriores ao **mês anterior**: janeiro de 2027 vai de dezembro de 2025 a novembro de 2026; empresa nova fica na 1ª faixa e com fator R de 0,28 no 1º e no 2º mês, usa a média do 3º ao 13º e a soma do 14º em diante. **Acima de R$ 4,8 milhões** de RBT12 não há estimativa: a tela diz o limite e manda conferir no PGDAS-D. **Devolução de venda** (categoria de dedução com "devolução", "venda cancelada" ou "cancelamento de vendas", sem "compra") abate a receita do mês em que acontece e o RBT12 (Res. CGSN 140/2018, art. 17, a conferir). Toda a receita num anexo só; a conta com as receitas separadas é o item 32. **Não trata** o sublimite estadual de R$ 3,6 milhões. **Tabelas de 2027 e 2028** (Res. CGSN 196/2026, lida no Diário Oficial em 29/12/2026): da 1ª à 5ª faixa iguais às de 2026; na **6ª faixa a alíquota nominal é 0,1 ponto menor**, com a mesma parcela a deduzir, e a conta já usa isso (V7), **de 03/2027 a 12/2028**: a Res. CGSN 200/2026 (lida no DOU em 31/12/2026) suspende janeiro e fevereiro de 2027, que seguem a tabela de 2026 inteira (V9); a divisão entre os tributos de 2027 (CBS e IBS no lugar de PIS e Cofins) ainda não entra na divisão do DAS, só na simulação da regra 22. O valor oficial é o do PGDAS-D. (`motor/src/simples.rs`) **Devolução feita em 2027 de venda de 2026:** a Res. CGSN 196/2026 (lida só em resumo) manda ajustar o período de 2026; a conta abate no mês da devolução: **confirmar**. | |
| 20 | **Oportunidade de fator R:** quanto o DAS cai no Anexo III menos o INSS de **11%** do pró-labore extra (sem teto, conservador) e **sem** o IRPF do sócio, o que aparece junto do valor em toda tela ("antes do imposto de renda do sócio"). Premissa da oportunidade: também ficam fora os **10% retidos sobre lucros acima de R$ 50 mil por mês por sócio** (Lei 15.270/2025), que mudam a troca entre lucro e pró-labore; só texto, porque a conta não distribui lucros. A folha que falta é arredondada para cima, para o fator chegar mesmo a 28% depois do corte em duas casas (item 19). Folga abaixo de 30% vira risco. Só aparece acima de **R$ 1.000 por ano**. (`motor/src/oportunidades.rs`) Em 2027 a economia usa os Anexos III e V da tabela de 2026 (item 19). | |
| 21 | **Despesa acima do padrão:** alta de **20% ou mais** em 2 ou 3 dos últimos 3 meses contra a mediana dos 9 anteriores, com a média dos 3 meses também 20% acima e excesso anual de pelo menos **R$ 2.000**. Só despesas operacionais, financeiras (juros inclusive) e outras, sem folha, com gasto em pelo menos 6 dos 9 meses. Gasto pontual: um mês só, a partir de **R$ 1.000**. Recebíveis vencidos: a partir de **R$ 500**. | |
| 22 | **Reforma (Simples):** a fatia de CBS + IBS dentro do DAS, em 2027 e 2028, é a da tabela da Res. CGSN 196/2026 (Anexo V pela 199/2026), na alíquota de março (V9): da 1ª à 5ª faixa, CBS + IBS = Cofins + PIS/Pasep de hoje; na 6ª faixa, só a CBS, menor (Anexo I 34,02% em vez de 34,40%), sem IBS. Em outro ano, a fatia de Cofins + PIS/Pasep da partilha atual. Com o ISS no teto de 5% da receita (Anexos III e IV, 5ª faixa), a sobra vai em proporção aos outros tributos (LC 123, art. 18, § 1º-B, I); em 2027, CBS de 10,4% e IBS de 0,1% por fora, com crédito ao cliente empresa limitado ao pago no DAS quando fica dentro. (`motor/src/reforma.rs`) | |
| 23 | **Decisão de março de 2027:** o comprador do Simples não toma crédito cheio, e o código não sabe o regime dele. Por isso só a **S.A.** conta como quem toma crédito (não pode estar no Simples: LC 123/2006, art. 3º, § 4º, X); CPF, consumidor final e **condomínio** não tomam (o condomínio pode optar por ser contribuinte: conferir); todo o resto, inclusive CNPJ, Ltda, ME e EPP, fica **a confirmar** e entra como faixa. Se a recomendação muda dentro da faixa, a decisão é "confirmar os compradores"; se não muda, só se promete o crédito mínimo. O contador informa a parte que toma crédito no simulador e na calculadora pública. O semestre é metade da conta de 12 meses. Janelas: março (1º a 31) para julho a dezembro; setembro para janeiro a junho. | |
| 24 | **Calculadora pública, leitura das notas:** venda = itens com CFOP 5, 6 e 7.1xx (menos transferência entre filiais, x.151 a x.156), x.401/402/403/405, combustíveis (x.651 a x.656 e x.667), remessa com fim específico de exportação (x.501/502) e x.933 das notas emitidas pela empresa, e o valor do serviço da NFS-e (menos o desconto incondicionado). Valor do item = produtos − desconto + frete + seguro + outras despesas (IPI e ICMS-ST fora). Devolução (x.2xx, x.410/411, x.503/504 x.660 a x.662 e, na saída, 412/413) abate a venda daquele comprador ou a compra daquele fornecedor. Compra = nota em que a empresa é destinatária (venda do fornecedor) e nota de entrada emitida por ela (1, 2 e 3.1xx, menos transferência, e x.401/403/406/407, x.501 e x.651 a x.653). Ficam fora: canceladas (com o XML do evento junto), homologação, não autorizadas, repetidas (mesma chave) e operações sem venda (remessa, transferência, bonificação). NFC-e sem destinatário = consumidor final. Quem só emitiu venda a outras empresas da lista é tratado como fornecedor. Item com `indTot` = 0 (não compõe o total de produtos, como o serviço da NF-e conjugada) conta como venda pelo CFOP. (`site/decisao-de-marco/notas.js`) | |
| 25 | **Calculadora pública, totais:** 12 meses até o último mês com nota de venda; com menos meses, média × 12. O RBT12 do PGDAS-D, quando digitado, prevalece sobre a soma das notas. Sem notas de compra, compras = 0 (aviso na tela). Anexo sugerido: III para quem só emite NFS-e, II se mais da metade da venda é de produção própria (CFOP 5/6.101 e 5/6.401), I nos demais; o contador confirma. Serviços tomados sem NFS-e, aluguel e energia não entram nas compras. (`motor/src/reforma.rs`, `calcular_carteira`) A calculadora serve para a escolha de março de 2027 (item 23). | |

| 26 | **Diagnóstico do cliente, textos da decisão da janela:** optar por fora → "Autorizar o escritório a fazer a opção no Portal do Simples Nacional" dentro da janela; avaliar com os clientes → conversar com os clientes empresa sobre o preço, porque eles ganham o crédito; ficar no DAS → nada a fazer na janela; confirmar os compradores → informar quais dos principais estão no Simples. O valor em destaque é a economia no semestre, o crédito dos clientes empresa (avaliar; o mínimo, se há comprador a confirmar) ou o que optar custaria a mais, "evitados ficando no DAS". **Plano de ação:** o que é urgente primeiro (cobrar vencidos, caixa no vermelho: "agora"), depois a janela, o pró-labore ("a partir do próximo mês"), despesas ("neste mês") e, por último, ficar no DAS e manter o fator R. | ☐ Sim ☐ Não: |
| 27 | **Transição da reforma, fechamento de fevereiro de 2027** (Lucro Presumido e Real; `motor/src/transicao.rs`): **fevereiro de 2027 é o último mês de PIS/Cofins** e a CBS começa em 1º/03/2027, pelo acordo homologado no STF em 21/12/2026 (ministro Dias Toffoli) e pelo comunicado conjunto RFB/CGIBS de 23/12/2026. Vale já, mas falta o Plenário: a data pode mudar. Último PIS/Cofins: **3,65%** da receita (cumulativo) ou **9,25%** da receita menos 9,25% das compras com crédito (não cumulativo). Saldo credor: só o crédito que o débito do mês não consome soma ao saldo; o acumulado vem da EFD-Contribuições, para compensação ou ressarcimento na transição (LC 214/2025). Retenção nas notas de serviço a empresas: de **4,65%** para **1%** (só a CSLL) quando PIS/Cofins acabarem. Primeira CBS (março): receita × **10,4%** menos compras com crédito × 10,4%, sem o IBS de 0,1%. Compras com crédito = custos e despesas sem folha, impostos e financeiras. Base: o próprio mês depois que termina; antes, a média dos 3 últimos meses terminados. **Confirmar:** (a) se a retenção de 4,65% segue em janeiro e fevereiro: as fontes divergem (a IN RFB 2.356/2026 deixa só 1% de CSLL desde 1º/01; depois do acordo, há quem leia que os 4,65% seguem até fevereiro), a Receita não se manifestou e a tela não manda reduzir; (b) como ficam o IPI e o DAS de janeiro e fevereiro; (c) se a EFD-Contribuições de fevereiro é a última; (d) como usar o saldo credor depois de 28/02; (e) a data do inventário para o crédito de CBS sobre estoque (LC 214, art. 381): 31/12 ou 28/02. A conta não tira o ICMS da base nem dos créditos: a tela avisa. | ☐ Sim ☐ Não: |
| 28 | **Exportação para o Domínio** (`motor/src/dominio.rs`): arquivo no leiaute "Domínio Sistemas com Separador": `\|0000\|CNPJ\|` e, para cada par débito/crédito, `\|6000\|X\|\|\|\|` + `\|6100\|data\|código reduzido do débito\|código reduzido do crédito\|valor com vírgula\|\|histórico sem acento\|\|\|\|`, CRLF. Lançamento com várias partidas vira vários pares (cada conta fica com o mesmo débito e crédito). Ficam fora: saldos de abertura (o saldo já existe no Domínio) e pares que caem no mesmo código dos dois lados. Só sai mês com fechamento revisado. **Conferir na primeira importação**, numa empresa de teste do Domínio do escritório: o arquivo entra sem erro, o total importado bate com o da tela e o histórico aparece certo. Leiaute tirado de implementações abertas (o suporte do Domínio não abriu daqui). | ☐ Sim ☐ Não: |
| 29 | **Calculadora pública, NFS-e de cada leiaute** (`site/decisao-de-marco/notas.js`, conferido com 1.054 XML públicos): lê o padrão nacional, ABRASF 1.0 e 2.x (GISS, Betha, Ginfes, ISSNet, Thema, Goiânia, Nota Carioca por SOAP), São Paulo/Bauru e IPM. **Valor:** nacional e ABRASF = valor do serviço − desconto incondicionado; São Paulo = `ValorServicos`; IPM = `valor_total` − `valor_desconto`. Nota sem o campo do valor fica de fora com aviso (não entra como R$ 0). **Substituída** (ABRASF `NfseSubstituicao`, ou apontada na substituta por `NfseSubstituida`; nacional `chSubstda` ou evento 105102) sai e a substituta conta. **Cancelada:** `NfseCancelamento`, evento 101101, São Paulo `StatusNFe` C, IPM com situação "cancelada" ou "substituída", e `DescricaoCancelamento` preenchida (provedor Centi, visto em um só arquivo: confirmar). A mesma nota baixada no portal nacional e no da prefeitura conta uma vez (chave nacional de 50 dígitos). **Não contam:** DPS ou RPS sem a NFS-e emitida, CT-e e MDF-e (o resumo pede as vendas da transportadora pela planilha) e o leiaute antigo da DSF (Campinas), que não traz o CNPJ do prestador em cada nota. | |
| 30 | **CNPJ alfanumérico** (`motor/src/util.rs`): emitido desde 31/07/2026 só para inscrições novas; 12 posições com letras ou números e 2 dígitos verificadores (módulo 11 com o valor ASCII − 48). O cadastro avisa quando o dígito não bate, mas não impede. No arquivo do Domínio (item 28) o CNPJ sai com as letras: **conferir na primeira importação de uma empresa assim**. | |
| 31 | **Notas fiscais × receita, no app** (`motor/src/fiscal.rs`, tela Notas fiscais): a venda de cada nota segue o item 24 e só contam as notas autorizadas em que o CNPJ do cliente aparece (matriz e filiais têm a mesma raiz); cancelada, substituída, de homologação e de outra empresa ficam de fora, com a contagem na tela. O cancelamento vale mesmo se o arquivo do evento chegar antes da nota. **Ligação com a receita bruta lançada:** (1) número da nota no documento do lançamento, ou na descrição quando ela cita nota, somando as parcelas; (2) mesmo valor ao centavo e até **5 dias** de distância, com o mesmo comprador ou comprador desconhecido; (3) cupons somados no dia; (4) cupons somados no mês. Nota lançada em outro mês (até **100 dias**) não é pendência: aparece como linha da conta. A conferência de cada leitura aponta, nos últimos **3 meses**, nota sem receita e receita de nota cancelada. | |
| 32 | **DAS com as receitas separadas** (`motor/src/segregacao.rs`; LC 123/2006, art. 18, e Res. CGSN 140/2018, art. 25). Repartição dos Anexos I a V da LC 155/2016, com o ISS limitado a 5% da receita. Cada tributo que sai é calculado pela fração exata e arredondado sozinho. **Sai o ICMS:** revenda com CSOSN 500 (ou CST 60 e 61). **Saem PIS e Cofins:** revenda com CST 04 ou 05, e bebida fria no varejo com CST 06 (Lei 13.097/2015, art. 28; SC Disit/SRRF07 7.010/2018). CST 06 dos outros produtos (cesta básica) **não** sai. **Sai o ISS:** serviço com ISS retido. **Exportação** (CFOP 7.xxx, x.501, x.502): saem PIS, Cofins, IPI e ICMS; serviço exportado ainda não é reconhecido e fica sem separar. **Anexos:** produção própria no II (padaria, restaurante e outros que preparam no local ficam no I), serviço no III se a empresa é do I ou II, o resto no I; mesma RBT12 para todos. Produto com NCM da lista do monofásico e CST comum fica **fora do valor**, como a conferir. Devolução abate a receita do mês, esteja na nota ou só no lançamento; quando a base é a das notas, a devolução sem nota não abate, e a tela avisa. **Janeiro e fevereiro de 2027:** a partilha segue a da LC 155/2016, e o PIS e a Cofins saem do monofásico; não achamos como fica a partilha desses dois meses com a CBS adiada: **confirmar**. | |
| 33 | **DAS possivelmente pago a mais:** DAS com o mês de apuração escrito na descrição ("DAS 10/2026", "DAS outubro/2026") menos a conta do item 32. **Guia sem o mês fica "a conferir" e nunca vira valor**, porque pode ser a do mês anterior; data de pagamento ou de vencimento, ou dois meses na mesma descrição, também não valem. O valor é limitado aos tributos que saíram; até **1%** acima é arredondamento, e mês com DAS mais de **10%** acima da conta cheia fica fora do valor, a conferir (guia em dobro, multa ou receita que falta). Supõe regime de **competência**; no de caixa, conferir mês a mês. Soma os meses com nota dos últimos **5 anos**; aparece nas oportunidades a partir de **R$ 200**. PIS e Cofins: devolução na Receita Federal; ICMS: no Estado; ISS: no município. PIS e Cofins separados até **fevereiro de 2027** (mesma data do item 27, com aviso na tela em janeiro e fevereiro de que a fatia de PIS e Cofins do DAS pode sair como **CBS e IBS, conforme o CGSN decidir, com o mesmo total**; a CBS entra em março; as regras novas da Res. CGSN 190/2026 ainda não estão na conta). Bebida servida junto com refeição tem entendimento divergente: conferir caso a caso. | |
| 34 | **Resultado por dia** (`motor/src/diario.rs`), sempre prévia até a aprovação. **Natureza pelo grupo da DRE:** *variável* = Custos, menos folha; *imposto* = Deduções, IRPJ e CSLL; *fixo* = as demais despesas que apareceram em **todos** os 3 meses anteriores (2, se só há 2). Variável e imposto do mês são repartidos pelos dias na proporção das vendas; o fixo, por igual entre os dias. Mês completo fecha com a DRE ao centavo no resultado; o estorno de gasto (receita lançada em conta de gasto) abate o gasto da mesma natureza e não conta como venda; a devolução lançada em conta de receita aparece aqui como custo variável. | |
| 35 | **Custo fixo previsto:** mediana dos 3 meses anteriores até o lançamento chegar; depois, o real. Conta com mais de 2 lançamentos por mês: o lançado mais o previsto dos dias que faltam. **Fora do padrão:** conta que não é de todo mês (inteira) ou o que passou da mediana em mais de **20%** e pelo menos **R$ 1.000** (só o excesso); entra no dia em que chegou, sem diluir. Despesa sem categoria é reconhecida pela contraparte. | |
| 36 | **Projeção do mês:** vendas até hoje + a média do que entrou depois deste dia nos 3 meses anteriores × ritmo do mês (peso = vendas ÷ (vendas + 100), entre 0,5 e 2). Variável e imposto pela taxa dos 3 meses, nunca abaixo do já lançado. Gasto eventual **não** é previsto. IRPJ e CSLL trimestrais entram diluídos pela taxa: **conferir**. **Faixa:** pior erro para baixo e para cima da mesma conta refeita em até 6 meses anteriores, no mesmo dia; com menos de 3 testes não há faixa. O teste usa a data de competência, não a de chegada. | |
| 37 | **Até onde vai o dado:** último dia com lançamento; com mais de uma fonte de vendas, a mais atrasada. Mais dias seguidos sem venda do que o maior intervalo dos últimos 3 meses = dado que falta, não venda zero. **O mês se paga** no dia em que receita − variável − imposto cobre o fixo do mês inteiro mais o que veio fora do padrão e continua coberto até o fim: mês que termina com prejuízo não se pagou. | |
| 38 | **Avisos do mês em curso** (`motor/src/avisos.rs`), sempre "possível", só para o escritório, do maior valor para o menor e sem total. **Conta que faltou:** mesma conta e contraparte em **4** meses seguidos (receita: **6**), até 3 vezes por mês, no mesmo dia com até **5** dias de diferença e valor a até **40%** da mediana (receita: 20%). Avisa **3** dias depois do dia mais tarde em que já veio, só se a mesma fonte já trouxe dado desse dia e o valor é de **R$ 200** ou mais. Não avisa se há lançamento novo que a explique (mesmo fornecedor em outra conta, outro fornecedor na mesma conta, ou sem conta com valor parecido), se foi cancelada ou se entrou no fim do mês anterior. Três ou mais faltando, e mais da metade das esperadas: é dado que não chegou, e nenhuma é avisada. Conta que vence nos últimos dias do mês só aparece no fechamento. | |
| 39 | **Avisos de gasto e de nota, no mês em curso.** *Gasto fora do padrão:* a detecção da regra 35, só com **R$ 1.000** ou mais na conta e, se ela já veio antes, **20%** acima do maior dos até 6 meses anteriores. *Venda sem nota e nota sem venda:* a comparação de Notas fiscais, até **5** dias antes do último dia em que há notas e vendas; só para quem tinha as duas pontas em **90%** do valor nos 3 meses anteriores; mínimo **R$ 100**. Venda e nota de mesmo valor, uma em cada lista, contam como a mesma. | |
| 40 | **Lucro Presumido, IRPJ e CSLL do trimestre** (`motor/src/presumido.rs`; Lei 9.249/1995, arts. 3º, 15 e 20): base = receita bruta (menos devoluções de venda) × percentual da atividade + receitas financeiras e outras receitas, inteiras. **IRPJ** 15% + 10% do que passa de R$ 20 mil por mês (R$ 60 mil no trimestre); **CSLL** 9%. Presunção IRPJ/CSLL: comércio, indústria, transporte de cargas e serviço hospitalar **8%/12%**; transporte de passageiros **16%/12%**; revenda de combustíveis **1,6%/12%**; serviços em geral **32%/32%**; obra por empreitada com todo o material **8%/12%**. Quem escolhe a atividade é o escritório; com mais de uma, ele informa a parte fixa da receita de cada. Trimestre em andamento: vai até o mês da tela, com o limite do trimestre inteiro. **Confirmar:** competência ou caixa; se todas as contas de "outras receitas" entram na base (venda de bem entra só pelo ganho); empresa aberta no meio do trimestre (o limite do adicional é menor; a tela só avisa). Os 16% de IRPJ para quem só presta serviço e fatura até R$ 120 mil no ano (Lei 9.250/1995, art. 40) não estão na conta: a tela avisa. | |
| 41 | **Presunção maior acima do limite: 10% em 2026, 20% em 2027** (LC 224/2025; LC 239/2026; IN RFB 2.305/2025, na redação da 2.306/2026): na receita bruta que passa de **R$ 1,25 milhão no trimestre**, o percentual é multiplicado por 1,10 em 2026 (32% → 35,2%) e por **1,20 em 2027** (32% → 38,4%), na proporção da receita de cada atividade. IRPJ desde **janeiro de 2026**; CSLL desde **abril de 2026**. Os 20%: IRPJ desde **janeiro de 2027**, CSLL desde **março de 2027**. No 1º trimestre de 2027, o excedente da CSLL se divide pela receita dos meses: janeiro e fevereiro com 10%, março com 20%. **Acerto no 4º trimestre:** limite do ano de R$ 5 milhões (CSLL em 2026: **R$ 3,75 milhões**, contados na receita de abril a dezembro); se os trimestres anteriores contaram mais do que o ano passou, eles são refeitos na proporção e a diferença sai do 4º trimestre. O acerto só entra com dezembro e o ano inteiro na base. Receitas financeiras e ganhos **não contam** no limite. **Confirmar:** (a) contar só abril a dezembro na CSLL de 2026 é leitura nossa do limite de R$ 3,75 milhões; (b) empresa aberta no ano; (c) o que fazer quando o acerto passa do imposto do trimestre; (d) a divisão da CSLL no 1º trimestre de 2027 é escolha nossa, porque a lei não diz como; (e) se o limite por trimestre e o acerto do ano seguem iguais em 2027. A regra é discutida no STF, sem julgamento, com liminares nos dois sentidos: a tela avisa. | |
| 42 | **Lucro Presumido, PIS/Cofins e CBS do mês:** até **fevereiro de 2027** (mesma data do item 27), 3,65% da receita bruta do mês, sem as outras receitas; depois, receita × **10,4%** menos compras com crédito × 10,4%, com a regra de compras do item 27, sem o IBS e nunca abaixo de zero. Sobra de crédito não passa para o mês seguinte (a tela avisa). **Combustíveis:** a receita fica fora do PIS/Cofins, já recolhidos na refinaria ou na distribuidora, e a CBS de quem os revende **não é estimada**. Outros produtos monofásicos (bebidas, remédios, autopeças) ainda **não** saem da base. A CBS é tratada como cobrada por fora e não entra na base do IRPJ e da CSLL. A conta não tira o ICMS da base, não separa saúde, educação, transporte de passageiros nem profissões regulamentadas, que podem ter redução. Retenções: item 54. | |
| 43 | **Imposto já lançado ao lado da estimativa** (só para o escritório): soma, no mesmo período, as despesas cuja conta tem IRPJ ou CSLL no nome e as que têm PIS, Cofins ou CBS; ficam fora as de retenção, parcelamento, multa e juros. A diferença não é mostrada como valor a pagar nem a recuperar: a guia lançada pode ser de outro trimestre. | |
| 44 | **Pergunta: devolução lançada direto na conta de Vendas abate o DAS?** Hoje **não**: só abate a base do DAS e o RBT12 a devolução lançada em conta de dedução (item 19). O mesmo vale para a base do Lucro Presumido (item 40), a receita da tela Notas fiscais e a comparação por CNAE. Exemplo: venda de 1.000 e devolução de 100 em Vendas = receita líquida de 900 na DRE (a devolução vai para as deduções, item 7) e base do DAS de 1.000. Deve passar a abater em todas? Em 2027, devolução de venda de 2026 ajusta o período de 2026 (Res. CGSN 196/2026, a conferir). | |
| 45 | **Entradas e saídas de caixa não contam a transferência entre contas da própria empresa.** É transferência a conta fora do resultado com "transferência" no nome. Sai das duas só o que aparece dos dois lados no mês (a menor das pontas): o **saldo não muda**, e transferência com uma ponta só continua contando. Aporte, empréstimo, resgate, aplicação e distribuição de lucro **continuam** em entradas e saídas. Mês aprovado antes desta regra fica como foi aprovado. (`dados/src/metricas.rs::caixa`) | |
| 46 | **"O que mudou": devolução não é venda.** O número de vendas e o valor médio contam só vendas; a devolução lançada em conta de receita aparece como causa própria ("Mais devoluções"). Os custos continuam comparados com a receita já sem as devoluções. (`motor/src/causas.rs`) | |
| 47 | **Simples ou Lucro Presumido, o que se compara** (`motor/src/comparar.rs`): até **12 meses terminados** e com lançamentos; com menos, soma só os que existem e não projeta o ano. Simples = o DAS de cada mês (itens 19 e 32), mais o que se paga fora dele: os 20% e o RAT no Anexo IV, e ICMS e ISS quando a receita de 12 meses passa de R$ 3,6 milhões. Presumido = IRPJ, CSLL e PIS/Cofins ou CBS (itens 40 a 42) + INSS da empresa + ISS, ICMS e IPI. Trimestre cortado pela janela entra pela diferença entre a conta até o fim e a conta até o mês anterior. Receita com PIS e Cofins já recolhidos, provada pela nota, sai dos dois lados; o ISS retido **não** sai, porque é custo da empresa nos dois regimes. | |
| 48 | **INSS da empresa sobre a folha** (Lei 8.212/1991, art. 22): **20%** sobre salários e pró-labore; **RAT** (com o FAP) e **terceiros** só sobre salários. Base: contas de folha dos lançamentos, sem FGTS, INSS e encargos, ou a média do mês que o escritório informa. O informado troca só a conta dele (salários ou pró-labore); no fator R, o resto da folha lançada, com FGTS e INSS, continua. No Anexo IV, 20% + RAT fora do DAS, **sem** terceiros. **Confirmar:** folha lançada pelo valor líquido (a tela pede o bruto); terceiros no Anexo IV, em que as fontes divergem; 13º e férias quando a janela não tem 12 meses. **Desoneração da folha** (Lei 12.546/2011 com a transição da Lei 14.973/2024), só no Presumido e **só quando o escritório informa** a alíquota antiga da CPRB (1%, 1,5%, 2%, 2,5%, 3% ou 4,5%; "não está" = 0): cada mês pela regra do seu ano, **2025** 5% da folha + 80% da CPRB sobre a receita; **2026** 10% + 60%; **2027** 15% + 40% (4,5% vira 1,8%); **2028** em diante 20% e sem CPRB. Vale para salários e pró-labore; RAT e terceiros não mudam; na transição o **13º** lançado não paga a parte da folha (a média informada entra inteira). Sem a informação, 20%. CNAE de setor típico (TI, call center, construção, transporte, comunicação, têxtil, confecção, calçados, máquinas, veículos, proteína animal, eletrônicos) só faz a tela **perguntar**, sem mudar o resultado; sem CNAE, o campo aparece sem aviso. A opção pela CPRB é **anual** (pagamento de janeiro) e a empresa pode ficar nos 20%: quando os 20% sairiam mais baratos num ano, a tela avisa quanto. Exemplo: folha R$ 50.000 e receita R$ 400.000 por mês, CPRB de 1%, em 2027: 7.500 + 1.600 = **R$ 9.100** contra R$ 10.000; com 4,5%, R$ 14.700. **Confirmar:** o 13º; a condição de manter os empregados de 1º de janeiro (não verificada); base da CPRB sem tirar exportação; no Anexo IV o lado do Simples segue com 20% (a tela avisa). | |
| 49 | **Quando a tela não aponta o regime mais barato.** *Falta informar:* atividade, anexo (de quem está fora do Simples), RAT, terceiros, salários ou pró-labore que não estão nos lançamentos (quem não tem informa 0), ISS (serviço), ICMS (venda e transporte) ou IPI (Anexo II). ISS e ICMS só vêm dos lançamentos para quem já está fora do Simples e tem o imposto em todos os meses com receita. *A confirmar:* diferença menor que **10%** do regime mais barato; menos de **6 meses**; mais de uma atividade; valor marcado como suposição; anexo e atividade que não combinam; **transporte** (cargas ou passageiros) em qualquer anexo, porque no Simples ele vai ao Anexo III sem o ISS e com o ICMS do Anexo I (LC 123/2006, art. 18, § 5º-E) e a conta do DAS não faz essa troca (item 59); resultado que se inverte ou fica pequeno com a CBS; revenda de combustíveis. Os limites de 10% e 6 meses são escolha nossa. **CBS:** a conta principal usa as regras de cada mês; ao lado, os mesmos meses são refeitos com a CBS de 10,4% no lugar do PIS/Cofins, sem contar que o cliente empresa recupera a CBS. | |
| 50 | **Quando dá para trocar de regime.** A opção vale o ano inteiro. **Sair do Simples:** exclusão por opção comunicada até **31/12**, com efeito em 1º de janeiro seguinte; comunicada em janeiro, só vale no outro ano. **Entrar no Simples:** pedido de **1º a 30 de setembro** para o ano seguinte (em 2026, até **15/10**, Res. CGSN 194/2026). O Presumido se confirma no pagamento do IRPJ do 1º trimestre, até o fim de abril. **Confirmar** no Portal do Simples: a mudança de janeiro é atribuída à LC 227/2026 e à Resolução CGSN 190/2026, que não lemos, e a página do gov.br ainda diz que a exclusão pedida em janeiro vale no mesmo ano, e para 2028 ainda não há calendário publicado que tenhamos visto. A "opção de 4 a 29/01" de 2027, citada num resumo de busca, é a do **Simei** (MEI), segundo o roteiro da Receita e outra fonte, ambos só em resumo: não muda esta regra, que não trata o MEI. | |
| 51 | **Lançamento não é venda.** "Número de vendas" e "valor médio por venda" só aparecem quando a receita bruta tem **10 ou mais lançamentos** no mês, nos dois meses comparados; com menos (receita lançada por semana, quinzena ou mês), a causa é só "Receita bruta maior/menor". (`motor/src/causas.rs`, `VENDAS_MINIMAS`) | |
| 52 | **Caixa: receita lançada somada.** Receita que aparece 1 ou 2 vezes por mês sem cliente em nenhum lançamento, ou 2 vezes em todos os meses ("vendas da 1ª quinzena"), não tem data diária confiável: o valor típico do mês (mediana de 3 períodos de 30 dias) entra por igual todo dia (÷ 30), e a hipótese aparece na tela. Receita de contrato (um cliente, uma vez por mês) continua no dia de costume. (`motor/src/caixa.rs`) | |
| 53 | **Planilha: linha sem conta.** Numa planilha que tem coluna de conta, a linha com a conta vazia fica **sem categoria** e vai para o pedido ao cliente; não vira uma conta com o nome do histórico. Sem coluna de conta, o histórico continua sendo a conta. (`motor/src/planilha.rs`) | |
| 54 | **Lucro Presumido: retenções na fonte abatidas** (L4; Lei 9.430/1996, art. 64; Lei 10.833/2003, arts. 30 a 36; IN RFB 1.234/2012; LC 116/2003, art. 6º): o que o cliente reteve sai do imposto do mesmo tipo. Conta com "retido", "retenção" ou "IRRF" no nome: **IR** abate o IRPJ do trimestre, **CSLL** a CSLL do trimestre, **PIS e Cofins** o PIS/Cofins do mês, **ISS** o ISS do mês. Nunca abaixo de zero; a sobra vira aviso (compensação é do contador). Retenção conjunta (CSRF, PCC, 4,65%) sem a parte de cada um fica fora, com aviso. Depois de fevereiro de 2027 (CBS), PIS e Cofins retidos não se abatem: aviso. A comparação de regimes usa o imposto **antes** das retenções (retenção é antecipação, não custo). **A confirmar pelo contador:** o mês em que a retenção abate (data do pagamento da nota, não a de competência); a retenção de IRRF sobre aplicação financeira, que também entra. (`motor/src/presumido.rs`, `retencao`) | |
| 55 | **Lucro Presumido: ISS do mês** (L4; LC 116/2003, arts. 7º e 8º-A): receita das atividades de serviço (serviços em geral, hospitalar, obra) × a alíquota do município que o escritório informa (2% a 5%; a mesma da comparação de regimes) − ISS retido pelo tomador. Sem a alíquota, o ISS não entra e a tela pede. Não trata ISS fixo de sociedade de profissionais (DL 406/1968, art. 9º) nem base reduzida de obra. **Reforma:** de 2029 a 2032 o ISS cai aos poucos e o IBS entra (EC 132/2023); a conta usa o ISS cheio e avisa. **A confirmar pelo contador.** | |
| 56 | **Arredondamento do Presumido** (L4; leitura nossa, a lei não decide): cada valor em R$ que a conta mostra vai ao centavo (meio para cima) antes de entrar na linha seguinte: a receita de cada atividade (a última leva a sobra), o excedente, a base de cada faixa de presunção, o imposto, o adicional, o débito e o crédito da CBS, o ISS e o ICMS de cada mês e cada parcela do INSS. Assim a conta da tela fecha e é a mesma do DARF, que leva a base em centavos. É o item 40-B citado no revisor. **A confirmar pelo contador.** | |
| 57 | **Acerto do ano do Presumido: quando a base tem o ano** (L4; leitura nossa, item 41-A do revisor): basta haver lançamento desde o começo do período que conta (janeiro; abril na CSLL de 2026). Mês vazio depois disso é mês sem venda, não dado que falta. O ajuste mostrado é o que coube no imposto do trimestre; devolução maior que a venda mostra a receita em zero. **A confirmar pelo contador.** | |
| 58 | **Folha informada também no fator R** (L4; leitura nossa, item 19-A do revisor): na comparação de regimes, a média de salários ou de pró-labore que o escritório informa troca a conta dela também no fator R, nos meses da janela (em início de atividade, nos meses com receita) e no próprio mês. Mês vazio no meio da janela conta como mês (paga o INSS informado). Salário informado zero dispensa RAT e terceiros. **A confirmar pelo contador.** | |
| 59 | **Transporte na comparação de regimes** (L4; LC 123/2006, art. 18, § 5º-E): no Simples, transporte de cargas e de passageiros intermunicipal vai ao Anexo III sem o ISS e com o ICMS do Anexo I. A conta do DAS não faz essa troca: com transporte, a comparação fica sempre **a confirmar**. **A confirmar pelo contador**, e se vale a pena fazer a troca no motor. | |
| 60 | **MEI: DAS-MEI fixo do mês** (L4; LC 123/2006, art. 18-A, § 3º, V, e art. 18-F; `motor/src/mei.rs`): INSS de **5% do salário mínimo** (MEI caminhoneiro: **12%**) + **R$ 1,00** de ICMS (comércio, indústria, transporte) e/ou **R$ 5,00** de ISS (serviços). Com o salário mínimo de **R$ 1.621,00 em 2026** (**a confirmar**: valor que conhecemos do decreto de dezembro de 2025): comércio ou indústria **R$ 82,05**; serviços **R$ 86,05**; comércio e serviços **R$ 87,05**; caminhoneiro **R$ 195,52**. Vence no dia **20** do mês seguinte; não depende da receita. Ano sem salário mínimo na tabela usa o último e avisa. A guia oficial sai do PGMEI. **A confirmar pelo contador.** | |
| 61 | **MEI: limite do ano** (L4; LC 123/2006, art. 18-A, §§ 1º, 2º, 7º e 10): **R$ 81.000** no ano (caminhoneiro: **R$ 251.600**). No ano da abertura, **R$ 6.750 por mês** desde a abertura, contando o mês dela (abriu em julho: R$ 40.500). Receita = receita bruta lançada menos devoluções, só dos meses desde a abertura. Exatamente no limite ainda é MEI. **Até 20% acima:** segue MEI até dezembro, paga o excesso pelo Simples no vencimento de janeiro e vira ME em 1º de janeiro seguinte (a conta estima o excesso pela 1ª faixa: 4% comércio e indústria, 6% só serviços; **a confirmar**). **Mais de 20% acima:** sai do MEI desde janeiro (ou desde a abertura) e recolhe tudo pelo Simples, abatendo o DAS-MEI pago. A partir de **80%** do limite a tela avisa, e também quando a média dos meses projeta passar antes de dezembro. **A confirmar pelo contador.** | |
| 62 | **MEI: DASN-SIMEI** (L4; LC 123/2006, art. 18-A, e Resolução CGSN 140/2018; artigo exato **a confirmar**): declaração do ano até **31 de maio** do ano seguinte. Atraso: **2% ao mês** sobre os tributos declarados (DAS-MEI dos meses de atividade), até **20%**, mínimo de **R$ 50,00** (com redução de 50% se entregue antes de intimação; não está na conta). **Reforma:** em 2027 o MEI segue no DAS fixo; a parte de CBS e IBS dentro dele depende de regulamento (**a confirmar**). | |

### De onde vieram as regras 19, 20 e 32 (corte do fator R e janela de 2027)

Nenhum texto oficial abriu daqui: tudo abaixo foi lido só pelo resumo da busca (28/12/2026).

- **Fator R em duas casas, sem arredondar:** [manual do PGDAS-D, 2018](https://www8.receita.fazenda.gov.br/simplesnacional/arquivos/manual/manual_pgdas-d_2018_v4.pdf) (0,2774 vira 0,27).
- **0,28 e 0,01:** Res. CGSN 140/2018, art. 26. Que nada mudou em 2027, só uma fonte diz ([Benway](https://benway.com.br/blog/fator-r-simples-nacional)).
- **Janela de 2027:** concordam a [Receita Federal, em apresentação de curso](https://www.gov.br/receitafederal/pt-br/acesso-a-informacao/acoes-e-programas/reforma-tributaria-do-consumo/curso/material-de-apoio/modulos-do-curso/rtc-cfc-18-modulo-temas-complementares-gustavo-salton-rotunno.pdf), o [e-Auditoria](https://www.e-auditoria.com.br/blog/como-calcular-simples-nacional/), o [Grupo Fisco Plan](https://www.grupofiscoplan.com.br/simples-nacional-reforma-tributaria-cgsn-190-191/) e o [Anexo 3](https://anexo3contabilidade.com.br/blog/simples-nacional-2027-resolucao-cgsn-190-o-que-muda).
- **Empresa nova em 2027 (1ª faixa e 0,28 no 1º e no 2º mês):** só o Anexo 3 detalha, com exemplo que a nossa conta repete ([primeiros meses](https://anexo3contabilidade.com.br/blog/empresa-nova-simples-2027-primeiros-meses-fator-r): 3º mês com RBT12 de R$ 240.000, 4,825%, DAS de R$ 1.447,50).

**Falta confirmar:** o texto das Resoluções CGSN 190 e 199/2026; se a Res. CGSN 190 vale mesmo de janeiro de 2027 em
diante, já que uma das fontes pergunta se o adiamento do IBS e da CBS a atinge; o fator quando não há folha nem receita
(usamos 0,01); a data de abertura, que o sistema não guarda: um mês vazio depois da abertura entra na média da lei e não
na nossa; e as tabelas de 2027 e 2028 ([Res. CGSN 196/2026](https://www.legisweb.com.br/legislacao/?id=504837)), que ainda **não** estão na conta.

### Tabelas de 2027 (Res. CGSN 196/2026, alterada pela 199/2026): por que não entraram na conta

Pesquisado em 28/12/2026. Nenhuma página abriu daqui (LegisWeb, DOU, normas da Receita, Senado, cópia do DOU
e blogs: todos bloqueados pela rede). Tudo abaixo é **resumo de busca**, a fonte mais fraca.

- **Faixas 1 a 5, total do DAS:** alíquotas nominais e parcelas a deduzir iguais às de 2026 em todos os anexos;
  muda só a divisão: CBS e um pouco de IBS no lugar de PIS e Cofins. Anexo I: CBS 15,33% + IBS 0,17% = 15,50%,
  o que PIS e Cofins somam hoje ([Coutinho](https://coutinho.com.br/conteudos/tabelas-simples-nacional-2027/),
  [Grupo Fisco Plan](https://www.grupofiscoplan.com.br/resolucao-cgsn-196-simples-nacional-ibs-cbs/),
  [Company Hero](https://www.companyhero.com/blog/tabela-simples-nacional-2027),
  [Rota Jurídica](https://www.rotajuridica.com.br/artigos/simples-nacional-na-reforma-tributaria-o-que-muda-com-a-resolucao-cgsn-no-196-2026/)).
  Anexo III, 2ª faixa: CBS 16,91% + IBS 0,19% = 17,10%, também o que PIS e Cofins somam hoje
  ([Meu Contador Online](https://www.meucontadoronline.com.br/blog/reparticao-do-das-2027/)). Se isso se confirmar, o
  DAS total de 2027 nessas faixas já sai certo com a tabela de 2026.
- **6ª faixa (2027 e 2028):** 0,1 ponto a menos na nominal, com a mesma parcela: Anexo II 29,90%, III 32,90% e IV 32,90%
  ([Grupo Fisco Plan](https://www.grupofiscoplan.com.br/resolucao-cgsn-196-simples-nacional-ibs-cbs/),
  [Conta Ágil](https://www.contaagil.com/contabilidade-digital/anexo-3-do-simples-nacional-atualizado/));
  Anexo I 18,90% ([Contaja](https://contaja.com.br/blog/tabela-simples-nacional/)); Anexo V 30,40%
  ([Conexes](https://conexescontabilidade.com.br/br/seo/tabela-simples-nacional-2027-anexos-e-a-cbs-no-das/),
  [Unicontabil](https://unicontabil.com.br/tabelas-simples-nacional-2027/)), mas outra fonte dá 30,50%
  ([Empresas do Brasil](https://www.empresasdobrasil.com.br/artigo/tabela-do-simples-nacional-2027-anexos-aliquotas-e-como-calcular-com-ibs-e-cbs)),
  e a repartição da 6ª faixa do Anexo I não fecha 100% numa das fontes. Fica fora da conta; a tela mostra a diferença
  possível (0,1% da receita do mês).
- **Indústria no Anexo I:** fontes discordam. Uma cópia do DOU citada na busca mantém o Anexo II (indústria) para 2027 e
  2028 (1ª faixa 4,50%, 6ª 29,90% e R$ 720.000); blogs dizem que a indústria vai para o Anexo I e o II fica só para a
  Zona Franca. O Fisco Plan diz que parte da imprensa pôs no Anexo I números do Anexo II. **Nada muda na conta.**
- **Anexo V:** a [Res. CGSN 199/2026](https://www.stj.jus.br/internet_docs/biblioteca/clippinglegislacao/Res_199_2026_CGSN.pdf)
  revogou o Anexo V da 196 e pôs outro, de 2027 em diante ([Comunidade Contábil](https://www.comunidadecontabilbrasil.com/noticias/post/simples-nacional-ganha-novas-regras-de-transicao-para-ibs-e-cbs-ajusta-ZlAOQkNvjh175zj),
  [Atlas Público](https://atlaspublico.com.br/noticias/comite-gestor-do-simples-nacional-define-ajustes-de-ibs-e-114214)).
  A 199 também troca a tabela do Anexo I de 2029 (6ª faixa volta a 19%).
- **CBS e IBS dentro do DAS:** só a divisão muda; a conta separada (item 32) e a simulação da reforma seguem com a
  fatia de PIS + Cofins de hoje, que bate com os números acima. A separação do monofásico em 2027 (se sai a CBS, o IBS
  ou os dois) **não** foi achada.

**Falta, e onde conferir:** abrir o texto da Res. CGSN 196/2026 e da 199/2026 no
[DOU](https://www.in.gov.br) ou nas [normas da Receita](http://normas.receita.fazenda.gov.br) (ato 155314 é a 199) e
conferir, para cada anexo de 2027: (1) as nominais e parcelas das faixas 1 a 5; (2) a nominal e a parcela da 6ª faixa;
(3) a repartição de CBS e IBS; (4) se a indústria continua no Anexo II; (5) o Anexo V da 199 (30,40% ou 30,50% na 6ª
faixa). Para abrir daqui, a rede precisa liberar `www.in.gov.br`, `normas.receita.fazenda.gov.br` ou `www.legisweb.com.br`.
Conferido, a mudança é só trocar a tabela da 6ª faixa por ano em `motor/src/simples.rs` (e a repartição, se ela não bater).

### De onde vieram as regras 40 a 42 e 47 a 50

Nenhuma foi conferida no texto oficial: os sites do governo não abriram daqui, e as páginas abaixo foram
lidas só pelo resumo da busca (27/12/2026).

- **40.** Fontes: só secundárias, que concordam entre si ([Paggo](https://www.paggo.com.br/blog/lucro-presumido), [Contabilidade Clara](https://contabilidadeclara.com.br/irpj-csll-terceiro-trimestre-lucro-presumido-2026/)); obra: [Contábeis](https://www.contabeis.com.br/artigos/61031/construcao-civil-percentual-do-lucro-presumido/). A lei não abriu daqui.
- **41.** Fontes: texto da IN em sites de legislação, visto só no resumo da busca ([LegisWeb 2.305](https://www.legisweb.com.br/legislacao/?id=488988), [LegisWeb 2.306](https://www.legisweb.com.br/legislacao/?id=489801)); CSLL de 2026: [IOB](https://noticias.iob.com.br/lucro-presumido/), [Econet](https://blog.econeteditora.com.br/acrescimo-10-lucro-presumido-novas-regras/). Divergência: antes da 2.306, o acréscimo só começava quando a receita acumulada do ano passava do limite; usamos a regra nova, por trimestre. Outras receitas no limite: um resumo do guia da Receita dizia que contam e [outras fontes](https://taxup.com.br/lucro-presumido-acrescimo-10-por-cento/) dizem que não; seguimos o "não". A regra está no STF sem julgamento, com liminares nos dois sentidos ([TRF-3](https://rotadajurisprudencia.com.br/2026/08/trf3-mantem-adicional-de-10-nos-percentuais-do-lucro-presumido-previsto-pela-lc-224-2025/), [TRF-4](https://rotadajurisprudencia.com.br/2026/08/trf-4-suspende-aumento-de-10-nos-percentuais-do-lucro-presumido-previsto-na-lc-224-2025/)): a tela avisa.
- **41, 20% em 2027.** LC 239/2026: página aberta em 28/12/2026 ([Omie](https://www.omie.com.br/blog/lucro-presumido-2027-lc-239-2026-acrescimo-20/)), que também diz que a lei não explica a divisão da CSLL no trimestre; no resumo da busca, [Ozai](https://www.ozai.com.br/lc-239-2026-lucro-presumido-acrescimo-20/), [Barbieri](https://www.barbieriadvogados.com/lc-239-2026-lucro-presumido/) e [Cepeda](https://cepeda.law/lc-239-2026-publicada-a-lei-do-ajuste-fiscal-que-eleva-para-20-o-acrescimo-aos-percentuais-de-presuncao-do-lucro-presumido-a-partir-de-2027/) concordam. O texto da lei não abriu daqui.
- **42.** Fontes secundárias: combustíveis, [Canella e Santos](https://canellaesantos.com/pis-e-cofins-para-postos-de-combustiveis-evite-a-bitributacao/); CBS fora da base, [Leles Magalhães](https://lelesmagalhaes.com/ibs-cbs-base-irpj-csll-lucro-presumido/), com ressalva da [Ozai](https://www.ozai.com.br/cbs-ibs-lucro-presumido-irrf-csrf/) de que o Fisco pode discordar. PIS e Cofins sobre receita financeira no cumulativo: as fontes achadas não são unânimes; seguimos o "não incide".
- **47 e 49.** Escolhas nossas de método, sobre as regras 19, 32 e 40 a 42. Sem fonte externa.
- **48.** Só fontes secundárias: 20%, RAT de 1% a 3% com FAP e terceiros ([Gupy](https://www.gupy.io/blog/inss-patronal), [Conta Azul](https://contaazul.com/blog/inss-patronal/), [Contábeis](https://www.contabeis.com.br/noticias/45435/inss-patronal-entenda-o-que-e-a-contribuicao-previdenciaria/)). Divergência: umas dizem que o Anexo IV não paga terceiros, outras que paga; seguimos o "não" (LC 123/2006, art. 13, § 3º, de memória, sem abrir o texto). Pró-labore sem RAT nem terceiros também é de memória (Lei 8.212/1991, art. 22, III).
- **50.** Entrada: portais e notícias ([CRC-SP](https://online.crcsp.org.br/portal/noticias/noticia.asp?c=11360), [Agência Gov](https://agenciagov.ebc.com.br/noticias/202609/simples-nacional-2027-entenda-os-novos-prazos-e-faca-sua-escolha-com-consciencia-e-tranquilidade), [Curitiba](https://www.curitiba.pr.gov.br/noticias/prazo-para-opcao-ao-simples-nacional-e-prorrogado-e-periodo-para-escolha-de-regimes-de-recolhimento-foi-atualizado/85210)). Saída até 31/12: fonte fraca, um [blog de contabilidade](https://www.meucontadoronline.com.br/blog/sair-do-simples-nacional-2027/) e um resumo de busca que cita uma Receita estadual. Presumido confirmado no pagamento da primeira quota: resumo da busca sobre as [perguntas e respostas da Receita, de 2020](https://www.gov.br/receitafederal/pt-br/assuntos/orientacao-tributaria/declaracoes-e-demonstrativos/ecf/perguntas-e-respostas-pessoa-juridica-2020-arquivos/capitulo-xiii-irpj-lucro-presumido-2020.pdf).

### Ronda de 28/12/2026: o que muda em 2027 nas regras 20, 22, 27, 33, 40, 42, 48 e 50

Só **uma** página abriu daqui (Contábeis); os sites do governo, do Senado, da Câmara e do CGIBS estão bloqueados
pela rede. O resto é **resumo de busca**. Nada mudou na conta.

- **CBS em 1º/03/2027, PIS e Cofins até 28/02/2027 (itens 27, 33 e 42).** Acordo homologado pelo ministro Dias
  Toffoli em 21/12/2026 nas ADIs 8.053 e 8.071, "excepcional, único e improrrogável": nos fatos geradores de 1º/01 a
  28/02/2027 vale o regime de 31/12/2026, com PIS, Cofins e IPI inteiros
  ([Contábeis, aberta](https://www.contabeis.com.br/noticias/81977/toffoli-homologa-acordo-e-adia-cobranca-da-cbs-das-novas-aliquotas-do-ibs-e-do-imposto-seletivo-para-1o-de-marco/);
  [IOB](https://noticias.iob.com.br/governo-stf-inicio-reforma-tributaria/),
  [Sovos](https://sovos.com/pt-br/blog/tributos/stf-adia-reforma-tributaria-cbs-ibs-marco-2027/)). O referendo do
  Plenário não tem data. É a data que a conta já usa.
- **Alíquota da CBS (itens 22, 27, 42).** Referência de **10,5%** para 2027 (Res. do Senado 61/2026, várias fontes,
  ex.: [Reforma Tributária](https://www.reformatributaria.com/reforma-tributaria-congresso-nacional/resolucao-senado-fixa-cbs-105-redutor-397-compras-publicas/));
  cobrados **10,4%**, com 0,1 ponto a menos em 2027 e 2028, por uma fonte só
  ([Guia Tributário](https://guiatributario.net/2026/12/11/definida-a-aliquota-da-cbs-em-2027/)). O IBS de 0,1% em
  2027 **não** foi confirmado nesta ronda.
- **Retenção (item 27): continua em aberto.** A IN RFB 2.356/2026 vale de 1º/01/2027 e deixa só 1% de CSLL
  ([Contábeis, aberta, de antes do acordo](https://www.contabeis.com.br/noticias/81924/retencao-na-fonte-mudancas-em-irrf-e-csll-comecam-em-2027/)).
  Depois do acordo, o [Grupo Studio](https://grupostudio.com.br/noticia/retencao-de-pis-e-cofins-em-janeiro-o-que-se-sabe-ate-agora/)
  lê que os 4,65% seguem até fevereiro, e a [Barbieri](https://www.barbieriadvogados.com/retencao-pis-cofins-janeiro-fevereiro-2027/)
  diz que a Receita não se manifestou. As duas leituras ficam registradas.
- **DAS de janeiro e fevereiro (item 33).** As tabelas da Res. CGSN 196/2026 já repartem CBS e IBS desde janeiro; a
  Res. CGSN 199/2026 não trata do adiamento ([HiveCon](https://hivecon.com.br/blog/simples-nacional-resolucao-cgsn-199-prazo-20-janeiro/);
  [Contábeis, aberta](https://www.contabeis.com.br/noticias/81985/simples-nacional-resolucao-cgsn-no-199-define-quando-ajustar-a-apuracao-de-ibs-e-cbs/)).
  Seguimos com PIS e Cofins até fevereiro; se o CGSN disser outra coisa, muda o nome do tributo e o caminho do pedido,
  quase não o valor.
- **Folha (itens 20 e 48).** Salário mínimo de 2027: **R$ 1.743** (Decreto 13.219/2026;
  [CNN](https://www.cnnbrasil.com.br/economia/governo-publica-decreto-e-novo-salario-minimo-passara-a-valer-a-partir-de-1o-de-janeiro-de-2027/),
  [O Liberal](https://www.oliberal.com/economia/decreto-fixa-salario-minimo-de-r-1-743-a-partir-de-janeiro-de-2027-1.1207067),
  [InvestNews](https://investnews.com.br/economia/lula-salario-minimo-r-1-743-novo-valor/)); a conta não usa o mínimo.
  Teto e faixas do INSS de 2027 **não saíram** (portaria em janeiro; projeções de R$ 8.893 a R$ 8.933,
  [IstoÉ](https://istoe.com.br/teto-do-inss-pode-chegar-a-r-8-933-em-2027-apos-nova-projecao-do-governo)); a conta usa
  11% sem teto. **Desoneração em 2027** (Lei 14.973/2024): 15% sobre a folha + 40% da alíquota antiga da CPRB, sem
  CPP no 13º; acaba em 2028 ([Cefis](https://blog.cefis.com.br/desoneracao-da-folha-de-pagamento/),
  [PwC](https://www.pwc.com.br/pt/consultoria-tributaria-societaria/trabalhista-e-previdenciaria/desoneracao-da-folha-de-pagamento.html),
  [Contábeis](https://www.contabeis.com.br/artigos/67166/desoneracao-da-folha-de-pagamento-de-2024-a-2027-como-aplicar-a-lei-14-973-2024/)).
  A conta não tratava a desoneração (item 48): entrou na demanda M3, só quando informada (abaixo).
- **IRPJ, CSLL e IRPF (itens 20 e 40).** Nenhuma mudança achada para 2027 além da LC 239/2026 (item 41): a CSLL maior
  é só de fintechs e o IRRF do JCP foi a 17,5% em 2026 (LC 224/2025). Isenção do IRPF até R$ 5 mil e 10% sobre lucros
  acima de R$ 50 mil por mês da mesma empresa valem desde 2026 (Lei 15.270/2025,
  [Migalhas](https://www.migalhas.com.br/depeso/460464/tributacao-de-10-sobre-dividendos-acima-de-r-50-mil)); nenhuma
  regra nossa calcula a distribuição de lucros.
- **Prazos (item 50).** Sair do Simples com efeito em 2027: comunicar até **31/12/2026**. Divergência nova: um resumo
  de busca ([e-Simples Auditoria](https://www.esimplesauditoria.com/reforma-tributaria-adiada-2027)) fala de uma
  "opção de 4 a 29/01" mantida; conferir no
  [roteiro da Receita](https://www8.receita.fazenda.gov.br/SimplesNacional/Arquivos/manual/Roteiro%20da%20op%C3%A7%C3%A3o%20pelo%20Simles%20Nacional%20para%20o%20ano%20de%202027.pdf).

### Demanda M3 (28/12/2026): desoneração na comparação, DAS de janeiro e fevereiro e lucros acima de R$ 50 mil

Duas buscas; a página da PwC não abriu (fora da rede). Tudo é **resumo de busca**.

- **Frações da desoneração (item 48).** 2025: 80% da CPRB e 25% dos 20% (5%); 2026: 60% e 50% (10%); 2027: 40% e 75% (15%);
  2028: 20% e fim da CPRB, sobre o art. 22, I e III (salários e pró-labore). Concordam a PwC (tabela, no resumo), o
  [Cefis](https://blog.cefis.com.br/desoneracao-da-folha-de-pagamento/), o
  [Guia Trabalhista](https://www.guiatrabalhista.com.br/guia/cprb-mudancas-2026.htm) e a
  [Lei 14.973/2024](https://www.planalto.gov.br/ccivil_03/_ato2023-2026/2024/lei/l14973.htm) (texto não aberto).
- **13º sem a parte da folha na transição:** [Demarest](https://demarest.com.br/wp-content/uploads/2024/09/DEMAREST_SP-12477384-v2-Demarest_Client_Alert_Lei_14973_2024.pdf)
  e [Barbieri](https://www.barbieriadvogados.com/a-reoneracao-progressiva-da-folha-de-pagamento-analise-juridica-e-projecao-de-impactos-da-lei-no-14-973-2024/);
  as outras não tratam. Fonte média: conferir.
- **A lei deixa escolher?** Sim: a CPRB é opcional, a escolha é feita no pagamento de janeiro (ou da primeira competência
  com receita) e vale o ano inteiro, sem volta (Barbieri; em 2026 o prazo foi até 20/02, [Trabalhista Blog](https://trabalhista.blog/tag/desoneracao-da-folha/)).
  Por isso a conta usa o que o escritório informa e só **avisa** quando os 20% sairiam mais baratos naquele ano.
- **Dúvidas para o contador:** a condição de manter o número de empregados de 1º de janeiro (não verificada pela conta);
  base da CPRB (a conta usa a receita menos devoluções, sem tirar exportação e as demais exclusões); empresa com mais
  de uma atividade (a CPRB só sobre a parte desonerada); se uma empresa do Anexo IV também usaria a desoneração no Simples.
- **DAS de janeiro e fevereiro (item 33):** nada novo nas fontes; só o texto da tela mudou.
- **Lucros acima de R$ 50 mil (item 20):** só premissa. Conferir se os 10% incidem sobre todo o lucro pago no mês ao
  sócio ou só sobre o que passa de R$ 50 mil: nesta demanda não houve busca para isso.

Itens 19 a 27, 40 a 42 e 47 a 50 também precisam de um especialista tributário antes de virar recomendação ao
cliente. O prazo de guarda dos dados (5 anos) é com o advogado, no termo do piloto.

## Calendário de obrigações e guias (demanda L2)

O calendário sai do regime e do perfil do cliente (folha, parcelamento). "Dia útil" = segunda a sexta menos os
feriados nacionais (item 10 e seguintes); feriados estaduais e municipais não entram. Todas **a confirmar**: as fontes
abaixo são as que conhecemos, sem leitura do texto oficial nesta demanda. (`motor/src/obrigacoes.rs`)

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 63 | **DAS do Simples:** dia **20** do mês seguinte; fim de semana ou feriado **prorroga** para o próximo dia útil (LC 123/2006, art. 21, III; Res. CGSN 140/2018, art. 40). | |
| 64 | **DAS do MEI:** dia **20** do mês seguinte, prorroga como o DAS. **DASN-SIMEI:** até **31/05** do ano seguinte, sem ajuste (Res. CGSN 140/2018, arts. 40 e 109). MEI com empregado ("tem folha") tem o **FGTS** no calendário (Lei 8.036/1990, art. 15: "todos os empregadores"; V7); a **DCTFWeb** do MEI segue fora: **confirmar**. | |
| 65 | **DCTFWeb (guia da previdência):** guia no dia **20** do mês seguinte; fim de semana ou feriado **antecipa** para o dia útil anterior (Lei 8.212/1991, art. 30, I, b). A entrega da declaração (dia 15) não entra como linha separada. Só para cliente marcado "tem folha". | |
| 66 | **FGTS Digital:** dia **20** do mês seguinte, **antecipa** (Lei 8.036/1990, art. 15, com a Lei 14.438/2022). Só para "tem folha". | |
| 67 | **DEFIS:** até **31/03** do ano seguinte, sem ajuste de dia útil (Res. CGSN 140/2018, art. 72). Aparece em março. | |
| 68 | **PIS e Cofins (Lucro Presumido):** dia **25** do mês seguinte, **antecipa** (Lei 11.933/2009). | |
| 69 | **IRPJ e CSLL (Lucro Presumido):** cota única no **último dia útil** do mês seguinte ao fim do trimestre (janeiro, abril, julho e outubro) (Lei 9.430/1996, art. 5º). Pagamento em 3 quotas ainda não entra. | |
| 70 | **Parcelamento:** uma parcela no **último dia útil** de cada mês, para cliente marcado "tem parcelamento" (regra geral dos parcelamentos da Receita e do Simples). O valor vem da guia. | |
| 71 | **Atrasada:** o vencimento passou e a guia está "a gerar" ou "enviada" (o cliente não abriu). Aberta e sem pagamento informado **não** conta como atrasada, porque o escritório não tem o dado do banco. **Lucro Real** ainda não entra (só a folha); a tela avisa. | |

### Demanda L1 (29/12/2026): notas direto do governo com o certificado A1 do cliente

Feito a partir do que conheço da NT 2014.002 (Distribuição DF-e da NF-e) e da documentação da API do Ambiente de
Dados Nacional da NFS-e. **Nenhuma chamada real foi feita**: os testes usam respostas gravadas, montadas à mão com CNPJ
fictício. Conferir na primeira chamada de homologação (`NOTAS_GOV_AMBIENTE=homologacao`), com um certificado de teste:

- **NF-e, endereço e ação SOAP:** `https://www1.nfe.fazenda.gov.br/NFeDistribuicaoDFe/NFeDistribuicaoDFe.asmx`
  (homologação `hom1`), SOAP 1.2, ação `.../nfeDistDFeInteresse`, `distDFeInt` versão 1.01, sem assinatura (só o
  certificado na conexão). Conferir se o servidor exige a cadeia da ICP-Brasil (`ICP_BRASIL_CA`).
- **NF-e, intervalo:** cStat 137 (nada novo) ou `ultNSU = maxNSU` → 1 hora sem consultar; 656 (consumo indevido) →
  1 hora. A busca diária pega até 20 páginas de 50 documentos por vez. Conferir se a SEFAZ hoje pede mais que 1 hora.
- **NF-e, quem consulta:** a consulta vai com o CNPJ do cliente (cadastro) e o certificado precisa ter a mesma raiz de
  CNPJ. Conferir se a filial consulta com o certificado da matriz.
- **NF-e, `cUFAutor`:** a UF do cliente, escolhida no envio do certificado. Conferir se qualquer UF serve.
- **NF-e recebida só em resumo (`resNFe`):** a SEFAZ só entrega o XML completo da nota de compra depois da
  manifestação do destinatário (ciência da operação, evento 210210), que exige XML assinado. Hoje o resumo fica guardado
  e a tela conta "só em resumo"; a manifestação automática é o próximo passo e precisa da decisão do escritório (dar
  ciência em nome do cliente é ato fiscal).
- **NFS-e, endereço e formato:** `GET https://adn.nfse.gov.br/contribuintes/DFe/{NSU}?lote=true` (homologação
  `adn.producaorestrita.nfse.gov.br`), resposta JSON com `StatusProcessamento`, `LoteDFe[].NSU`, `ChaveAcesso`,
  `TipoDocumento`, `ArquivoXml` (gzip + base64). Conferir os nomes dos campos, se o NSU pedido é inclusivo (o código
  aceita os dois), se 404 quer dizer "nenhum documento" e qual intervalo o ADN pede (usamos 1 hora, como na NF-e).
- **NFS-e, cobertura:** só aparecem notas de municípios que mandam a NFS-e ao Ambiente Nacional. A tela avisa.

## Memória do PGDAS-D e rascunho da DEFIS (Demanda L6)

A memória mostra, campo a campo, o que se digita no PGDAS-D do mês, com a conta do motor (`motor/src/pgdas.rs`).
Mês não aprovado sai como **PRÉVIA** na tela, no Excel e no PDF. Texto lido: Res. CGSN 140/2018 no DOU (publicação
original, sem as mudanças posteriores); o manual do PGDAS-D e o da DEFIS **não foram abertos** (o portal da Receita
só carrega com JavaScript), então os nomes dos campos estão **a confirmar**.

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 72 | **Receita por atividade:** a receita do mês é informada separada por atividade e marcação: revenda com **ICMS-ST** já recolhido, revenda **monofásica** (PIS e Cofins na indústria), **exportação**, **serviço com ISS retido** pelo tomador, produção própria e demais. O tributo já recolhido antes fica **zero** no DAS daquela parcela (Res. CGSN 140/2018, art. 25, § 1º, e LC 123/2006, art. 18, § 4º-A). A separação vem das notas com itens; sem notas com itens, vai tudo como "demais vendas" e a tela avisa. **Ainda não separa** (o escritório preenche): receita de **filial** (outro estabelecimento), **ISS devido a outro município**, isenção ou redução de ISS ou ICMS, **ISS fixo** (sociedade de profissionais), imunidade, **antecipação de ICMS** sem código na nota, **locação de bens móveis**, dois serviços em **anexos diferentes** no mesmo mês, **regime de caixa**, exportação com RBT12 próprio, **sublimite** de R$ 3,6 milhões para ICMS e ISS, e PIS/Cofins monofásico depois de 02/2027. | |
| 73 | **DAS tributo a tributo:** cada tributo (IRPJ, CSLL, Cofins, PIS, CPP, IPI, ICMS, ISS) é receita × alíquota efetiva × partilha, **arredondado ao centavo em cada tributo e em cada atividade**; o total é a soma. A diferença de centavos para a tela de Impostos (que arredonda o total) aparece como "arredondamento". Confirmar se o PGDAS-D arredonda assim. | |
| 74 | **DEFIS:** entrega até **31/03** do ano seguinte; em **situação especial** (extinção, fusão, cisão, incorporação), até 30/06 se o evento for no primeiro quadrimestre, senão até o último dia do mês seguinte ao evento (Res. CGSN 140/2018, art. 72, §§ 1º e 2º). Os nomes e a ordem dos quadros seguem o que conhecemos do programa da DEFIS: **confirmar** no manual. No **rascunho**, a Ledvia preenche só o que tem (receita e devoluções por mês, folha, DAS e IRPJ no DAS da memória, resultado do ano, distribuição lançada). **Ganho de capital, estoque inicial e final, saldo de caixa e banco, doações, número de empregados, dados por estabelecimento** e mudanças no quadro societário ficam "preencher no escritório". Mês não aprovado deixa a DEFIS inteira como prévia. | |
| 75 | **Lucro isento dos sócios na DEFIS:** sem escrituração contábil, o limite isento é a receita × presunção do IRPJ (**8%** comércio e indústria, **32%** serviços; Lei 9.249/1995, art. 15) **menos o IRPJ** pago no DAS; com escrituração, vale o lucro contábil (Res. CGSN 140/2018, art. 145, §§ 1º e 2º). A Ledvia mostra os dois números e o que já foi lançado como distribuição; o escritório decide qual usar. Serviço com presunção de 16% (transporte) ainda entra como 32%: **confirmar**. | |

### Demanda L7 (01/01/2027): resumo da folha importado

O escritório envia o resumo mensal da folha (CSV ou XLSX do sistema de folha) em Fontes. O código lê, confere e lança;
nada é calculado pela IA e não há cálculo de folha aqui: só o que o arquivo traz. Todas **a confirmar** com um
contador, sem leitura do texto oficial nesta demanda. (`motor/src/resumo_folha.rs`, `dados/src/folha.rs`)

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 76 | **Lançamento da folha:** os proventos (salário bruto) entram a débito em **4.2 Despesas operacionais › Salários e ordenados**, repartidos em títulos por quem recebe: líquido dos funcionários, INSS descontado, IRRF descontado e outros descontos (adiantamento, vale-transporte, faltas, pensão: um título "conferir o destino"). O **INSS da empresa** e o **FGTS** viram despesa (4.2 › INSS patronal sobre a folha; 4.2 › FGTS sobre a folha), só com a coluna no arquivo. Tudo a crédito em **2.1.1.01 Fornecedores e contas a pagar**; contas separadas de "salários a pagar" e "encargos a recolher" ainda não existem. | |
| 77 | **Vencimentos da folha:** salário líquido (e outros descontos) no **5º dia útil** do mês seguinte, **contando o sábado**, sem domingo e feriado nacional (CLT, art. 459, § 1º; IN SIT 1/1989). INSS descontado, IRRF descontado e INSS da empresa na **DCTFWeb**, dia 20, antecipa (regra 65). FGTS no **FGTS Digital**, dia 20, antecipa (regra 66). | |
| 78 | **Folha do fator R com a folha importada:** proventos + INSS da empresa + FGTS do mês (LC 123/2006, art. 18, § 24: folha de salários com os encargos). Provisões de férias e 13º só entram no diário se o arquivo trouxer a coluna, sem vencimento, e ficam **fora** da folha do fator R. Pró-labore não vem nesse arquivo. Se a folha também veio do extrato ou de outra planilha, a tela avisa para não contar duas vezes. | |
| 79 | **Leitura do arquivo:** coluna só "INSS" = desconto do empregado; "INSS empresa" ou "patronal" = encargo; colunas de base e de alíquota são ignoradas. A linha "Total" tem de bater com a soma dos funcionários, e proventos − descontos = líquido em cada um; folha que não fecha **não é lançada**. A estrutura escolhida pelo escritório fica lembrada para o mesmo formato de arquivo. | |

## Conferido no texto oficial em 29/12/2026 (demanda V7)

Cada regra de lei foi comparada com o texto aberto nesta data. **Igual**: o código faz o que o texto diz.
**Diferente**: o texto é claro e o código faz outra coisa. **Interpretação**: o texto não decide, ou o trecho que
decide não abriu. Regras de método nosso (3, 8 a 15, 17, 18, 21, 26, 31, 34 a 39, 43, 45 a 47, 49, 51 a 53, 56 a 58 e
71) e de prática contábil sem norma (1, 2, 4 e 5) não têm texto oficial a conferir.

**Textos abertos** (compilações da Câmara servidas pelo Senado, atualizadas até a data indicada; DOU para as
resoluções):

- LC 123/2006, compilada até 22/10/2026: <https://legis.senado.leg.br/norma/572878/publicacao/34621013>
- LC 214/2025 (publicação original): <https://legis.senado.leg.br/norma/40180341/publicacao/40181429>
- LC 227/2026: <https://legis.senado.leg.br/norma/42042119/publicacao/42256084>
- LC 224/2025: <https://legis.senado.leg.br/norma/41886467/publicacao/41889674>; LC 239/2026: <https://legis.senado.leg.br/norma/44462499/publicacao/44462719>
- Lei 9.249/1995: <https://legis.senado.leg.br/norma/551125/publicacao/34619641>; Lei 9.430/1996: <https://legis.senado.leg.br/norma/551306/publicacao/34619666>; Lei 7.689/1988: <https://legis.senado.leg.br/norma/549565/publicacao/34619857>; Lei 9.250/1995: <https://legis.senado.leg.br/norma/551126/publicacao/34619642>; Lei 9.718/1998: <https://legis.senado.leg.br/norma/551594/publicacao/34619738>
- Lei 8.212/1991: <https://legis.senado.leg.br/norma/550088/publicacao/34619955>; Lei 10.666/2003: <https://legis.senado.leg.br/norma/552542/publicacao/34620841>; Lei 8.036/1990: <https://legis.senado.leg.br/norma/549912/publicacao/34619927>; Lei 11.933/2009: <https://legis.senado.leg.br/norma/580156/publicacao/15747375>; Lei 15.270/2025: <https://legis.senado.leg.br/norma/41758136/publicacao/41762089>
- Feriados: Lei 662/1949 (com a Lei 10.607/2002) <https://legis.senado.leg.br/norma/542212/publicacao/34620063>; Lei 6.802/1980 <https://legis.senado.leg.br/norma/548678/publicacao/15645366>; Lei 14.759/2023 <https://legis.senado.leg.br/norma/38009421/publicacao/38014078>. Lei 6.404/1976: <https://legis.senado.leg.br/norma/548280/publicacao/34619484>
- Res. CGSN 140/2018, **texto original de 2018** no DOU: <https://www.in.gov.br/web/dou/-/resolucao-n-140-de-22-de-maio-de-2018-15742358>. A versão consolidada (normas.receita.fazenda.gov.br) não abriu: a página só carrega por um servidor bloqueado daqui e a busca dela recusou as chamadas. As mudanças de 2026 foram lidas nas próprias resoluções:
- Res. CGSN 190/2026: <https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-190-de-4-de-agosto-de-2026-724454118>; 196/2026: <https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-196-de-16-de-novembro-de-2026-745832719>; 199/2026: <https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-199-de-18-de-dezembro-de-2026-752249777>
- IN RFB 2.229/2024: <https://www.in.gov.br/web/dou/-/instrucao-normativa-rfb-n-2.229-de-15-de-outubro-de-2024-590495955>

**Não abriram ou não foram achados:** planalto.gov.br, portal.stf.jus.br e www.nfe.fazenda.gov.br (bloqueados); a
Res. CGSN 140 consolidada e a 194/2026; o decreto do salário mínimo de 2026; a resolução do Senado com a alíquota de
referência da CBS; a Lei 9.715/1998 (PIS de 0,65%); as INs de retenção e do FGTS Digital; a tabela de CFOP; o Anexo XV
da IN 2.229 (dígito do CNPJ). O acordo do STF sobre o fim do PIS/Cofins (regras 27 e 42) **não tem texto oficial lido**:
só as notícias já citadas.

| # | Dispositivo | Veredito |
|---|---|---|
| **6** | Lei 6.404/1976, art. 175: o exercício dura 1 ano e o término é fixado no estatuto | Interpretação: ano civil é o comum, mas o contrato social pode fixar outra data |
| **7** | Lei 6.404/1976, art. 187 (estrutura da DRE) | Interpretação: a lei dá os grupos; ligar palavra a grupo é método nosso |
| **16** | Lei 662/1949, art. 1º (redação da Lei 10.607/2002); Lei 6.802/1980, art. 1º; Lei 14.759/2023, art. 1º | Igual nos 9 feriados fixos. Interpretação: a Sexta-feira Santa não é feriado nacional em lei federal (entra porque não há expediente bancário) e o Carnaval, que conta como dia útil, pode não ter expediente bancário: perguntar ao contador |
| **19** | LC 123, art. 18, caput, §§ 1º, 1º-A, 5º-J, 5º-K, 5º-M e 24, e Anexos I a V; Res. CGSN 140, arts. 17, 22 e 26 (2018); Res. 190/2026 (arts. 21, 22 e 26 da Res. 140); Res. 196/2026 (Anexos de 2027 e art. 144-C) | Igual: as 5 tabelas (nominal, parcela e repartição, número a número), a fórmula da efetiva, o RBT12, o início de atividade, a janela de 2027, a 1ª faixa e o fator 0,28 no 1º e 2º mês de 2027, o corte em 28% e os fatores 0,28 e 0,01. **Diferente, corrigido:** a 6ª faixa de 2027 e 2028 tem nominal 0,1 ponto menor (Anexo I: 18,90%). Ex.: RBT12 de R$ 4,2 milhões, venda de R$ 350 mil, Anexo III: DAS de R$ 61.500,00 caiu para R$ 61.150,00 (R$ 350 a menos por mês). **Diferente, corrigido na V8 (30/12/2026):** (a) devolução maior que a venda do mês: o saldo abate os meses seguintes (art. 17, II), e a conta diz de que mês veio; (c) RBT12 acima de R$ 4,8 milhões com o ano em curso dentro do limite usa a última faixa (art. 22, § 5º, da Res. 140; a LC 123 não tem esse texto, o art. 22 dela trata de repasses); com o ano acima, a conta continua a recusar. **A decidir pelo contador:** (b) devolução feita em 2027 de venda tributada até 2026 ajusta o período original (art. 144-C, § 2º, na redação da Res. 196); o lançamento não diz de qual venda é, a conta abate no mês da devolução e mostra "Olhe aqui" com o valor e a regra. Interpretação: folha "paga" (caixa) × lançada (competência); o corte do fator R em duas casas não está no texto; quem era optante pelo regime de caixa em 2026 soma o que não recebeu em dezembro de 2026 (art. 144-C) e a conta não trata |
| **20** | Lei 8.212, arts. 21, 28, § 5º, e 30, § 4º; Lei 15.270/2025, art. 6º-A | Igual nos 11% (20% − 45% de dedução) e nos 10% sobre lucros acima de R$ 50 mil por mês. Diferente por escolha: a lei limita o INSS ao teto do salário de contribuição e a conta não (conservador). Ex.: pró-labore extra de R$ 15 mil, com o teto de 2025 (R$ 8.157,41, de memória, não lido), conta R$ 752 a mais de INSS por mês, e a oportunidade aparece menor |
| **22** | LC 214, arts. 344 e 347; Res. CGSN 196/2026, Anexo I de 2027 | Igual: IBS de 0,1% em 2027 e 2028 (0,05% + 0,05%) e, da 1ª à 5ª faixa, CBS + IBS do DAS = Cofins + PIS de hoje (Anexo I: 15,33% + 0,17% = 12,74% + 2,76%). Diferente, corrigido na V8: na 6ª faixa a CBS de 2027 é 34,02% do DAS (Anexo I); a conta mostrava 34,40%, que é CBS + IBS. Agora mostra CBS 34,02% + IBS 0,38% (o IBS é o que falta para 100%; a célula não foi relida). A divisão CBS × IBS dos outros anexos e faixas não foi lida: a tela mostra só a soma. **Revisto na V9 (31/12/2026):** a célula de IBS da 6ª faixa é "-" (zero) em todos os anexos; os 0,38% vão para IRPJ, CSLL e CPP. Interpretação: a CBS de 10,4% é a referência menos 0,1 ponto (art. 347); o valor da referência não foi lido |
| **23** | LC 123, art. 3º, § 4º, X; Res. CGSN 190/2026 (opção do IBS e da CBS: março para julho, setembro para janeiro) | Igual. O condomínio continua a confirmar |
| **24, 25, 28, 29** | Tabela de CFOP, leiautes de NF-e, NFS-e e Domínio | Não aberto |
| **27** | Acordo no STF | Sem texto oficial lido |
| **30** | IN RFB 2.229/2024, art. 1º (CNPJ de 14 posições alfanuméricas a partir de julho de 2026) | Igual no formato; o cálculo do dígito (Anexo XV) não foi lido |
| **32** | LC 123, art. 18, § 1º-B, I e II, e notas dos Anexos III e IV | Igual na repartição e no teto de 5% do ISS, que o § 1º-B, I manda passar "de forma proporcional", como a conta faz. Interpretação: as notas dos Anexos III e IV trazem percentuais arredondados em 2 casas (IRPJ 6,02% em vez de 6,015%) e o § 1º-B, II manda a sobra centesimal ao maior tributo: a divisão por tributo pode mudar alguns centavos; o total não muda |
| **40** | Lei 9.249, arts. 3º, § 1º, 15 e 20; Lei 7.689, art. 3º, III; Lei 9.430, art. 25; Lei 9.250, art. 40 | Igual. A obra com material a 8% vem de IN, não lida |
| **41** | LC 224/2025, art. 4º, § 4º, VII, § 5º, e art. 14; LC 239/2026, arts. 4º e 15 | Igual: 10% em 2026 e 20% em 2027 sobre a receita acima de R$ 5 milhões no ano, proporcional por período e por atividade; IRPJ desde janeiro (2026 e 2027), CSLL desde abril de 2026 e março de 2027 (4º mês depois da publicação). Interpretação: os itens (a) a (e) da regra |
| **42** | Lei 9.718, art. 8º; LC 214, art. 347 | Igual na Cofins de 3%. PIS de 0,65% não lido; CBS de 10,4% como na 22; o fim do PIS/Cofins em fevereiro de 2027 é o acordo do STF (27) |
| **44** | LC 123, art. 3º, § 1º (receita sem as vendas canceladas); Res. CGSN 140, art. 17 | Interpretação: o texto exclui a venda cancelada; em que conta ela foi lançada é pergunta ao contador |
| **48** | Lei 8.212, art. 22, I, II e III; Lei 10.666, art. 10 | Igual (20% sobre salários e pró-labore, RAT só sobre salários, FAP). Terceiros e desoneração não lidos |
| **50** | LC 123, art. 16, § 2º (redação da LC 214, art. 517, desde 2027); LC 227/2026, art. 181, IV, c (revoga o art. 31, § 4º, da LC 123 em 30/11/2026); Res. CGSN 190/2026 (arts. 6º, § 1º, e 81, I, da Res. 140); Lei 9.430, art. 26, § 1º | Igual: entrada de 1º a 30 de setembro para o ano seguinte; exclusão por opção a qualquer tempo, com efeito em 1º de janeiro seguinte (pedida em janeiro, vale no outro ano); Presumido no pagamento da 1ª quota. O prazo de 2026 (Res. 194) não foi lido |
| **54, 55** | Lei 9.430, art. 64; Lei 10.833, arts. 30 a 36; LC 116 | Não aberto nesta conferência |
| **59** | LC 123, art. 18, § 5º-E | Igual: transporte intermunicipal de cargas no Anexo III, sem o ISS e com o ICMS do Anexo I |
| **60** | LC 123, art. 18-A, § 3º, V, e art. 18-F, III; Res. CGSN 140, art. 101 (2018) e Res. 190/2026 | Igual: 5% (caminhoneiro 12%) do salário mínimo + R$ 1 de ICMS + R$ 5 de ISS. **Diferente, corrigido na V8:** de 2027 em diante o DAS-MEI tem também **CBS de R$ 0,994 e IBS de R$ 0,006** (art. 101, IV, e Anexo XIII, na redação da Res. 190): R$ 1,00 a mais por mês para todo MEI, pela leitura de que o inciso IV não depende de atividade. A conta soma o R$ 1,00 desde 01/2027 (a confirmar: a CBS e o IBS das outras empresas começam em 1º/03/2027, pelo acordo no STF; o arredondamento de cada parte na guia não foi lido). O salário mínimo de 2026 não foi lido |
| **61** | LC 123, art. 18-A, §§ 1º, 2º, 7º, III, e 10; art. 18-F, I | Igual. Interpretação: estimar o excesso pela 1ª faixa |
| **62** | Res. CGSN 140, arts. 109 e 118 (2018; § 3º do 118 na redação da 190) | Igual: até o último dia de maio; 2% por mês ou fração, até 20%, mínimo de R$ 50 |
| **63** | Res. CGSN 140, art. 40, caput e § 3º (2018) | Igual |
| **64** | Res. CGSN 140, arts. 40 e 109; LC 123, art. 18-C, § 1º, I; Lei 8.036, art. 15 | Igual no DAS-MEI e na DASN. **Diferente, corrigido:** o MEI com empregado deposita o FGTS ("todos os empregadores"); o calendário passou a mostrar o FGTS para MEI marcado "tem folha" (8% de um salário mínimo, R$ 129,68 por mês em 2026, que antes ficava sem lembrete). A DCTFWeb do MEI depende de IN não lida |
| **65** | Lei 8.212, art. 30, I, b, e § 2º, II | Igual |
| **66** | Lei 8.036, art. 15 (redação da Lei 14.438/2022) | Igual no dia 20. Interpretação: a lei não diz que antecipa; a regra do FGTS Digital não foi lida |
| **67** | Res. CGSN 140, art. 72, § 1º (2018) | Igual |
| **68** | MP 2.158-35, art. 18, II e parágrafo único, na redação da Lei 11.933, art. 1º | Igual |
| **69** | Lei 9.430, art. 5º, caput | Igual (as 3 quotas do § 1º continuam fora) |
| **70** | Res. CGSN 140, art. 54, II (2018) | Igual para o parcelamento do Simples; o da Receita (Lei 10.522) não foi lido |
| **L1** | Distribuição de NF-e e NFS-e | Não aberto (portal da NF-e bloqueado) |

### Corrigido em 30/12/2026 (demanda V8)

Correções no motor, a partir das leituras acima (o DOU não abriu de novo nesta data: a página pediu verificação;
nada foi relido, só aplicado o que a V7 registrou). Cada uma tem teste que cita o dispositivo e casos novos no
revisor independente (`scripts/revisao`, casos 380 a 395).

| # | O que mudou | Exemplo |
|---|---|---|
| **19** (a) | Saldo de devolução maior que a venda abate os meses seguintes (Res. 140, art. 17, II). A conta mostra de que mês veio, e o pacote do contador ganhou a linha "Saldo de devolução de meses anteriores" | Outubro com R$ 10 mil de venda e R$ 30 mil de devolução; novembro com R$ 100 mil, Anexo I, RBT12 de R$ 1 milhão: base R$ 80 mil, DAS de R$ 8.450,00 para R$ 6.760,00 |
| **19** (c) | RBT12 acima de R$ 4,8 milhões com a receita do ano até o mês dentro do limite: última faixa (Res. 140, art. 22, § 5º). Com o ano acima, recusa | RBT12 de R$ 5,4 milhões, 2026 até março com R$ 1,35 milhão, venda de R$ 450 mil, Anexo I: antes recusava; agora 12% e DAS de R$ 54.000,00 (em 2027, 11,9% e R$ 53.550,00) |
| **19** (b) | Devolução em 2027 com venda em 2026 (art. 144-C, § 2º): **a conta não muda**. Aviso "Olhe aqui" com o valor e a regra; o contador decide de qual venda é e, se for de 2026, retifica o PGDAS-D daquele mês | Devolução de R$ 5 mil em 03/2027 |
| **22** | Simulação "no DAS ou por fora" de 2027: CBS 34,02% + IBS 0,38% na 6ª faixa do Anexo I e a nominal 0,1 ponto menor. **Corrigido na V9:** não há IBS na 6ª faixa; a fatia é só a CBS de 34,02% | RBT12 de R$ 4,2 milhões, Anexo I: DAS de 12 meses de R$ 420.000,00 para R$ 415.800,00; CBS + IBS no DAS de R$ 144.480,00 para R$ 143.035,20 (na V9, R$ 141.455,16, só CBS) |
| **60** | DAS-MEI com CBS de R$ 0,994 + IBS de R$ 0,006 = R$ 1,00 de 01/2027 em diante (Res. 140, art. 101, IV, e Anexo XIII). **A confirmar:** o mês de início (março, se seguir o acordo no STF) e o arredondamento de cada parte | MEI de serviços em 01/2027: R$ 86,05 para R$ 87,05; caminhoneiro R$ 195,52 para R$ 196,52 |

A regra 20 (teto do INSS) ficou como estava, por escolha conservadora.

## Tabela de partilha conferida em 31/12/2026 (demanda V9)

Cada célula das tabelas do Simples foi lida no texto oficial e comparada, uma a uma, com o motor
(`motor/src/simples.rs`, `REPARTICAO`, `REPARTICAO_2027`, `FAIXAS`) e com o revisor independente
(`scripts/revisao/das.py`, digitado do texto e não do motor). Leitura por script nas páginas salvas, conferida à mão
nas células que mudaram.

**Textos abertos:**

- LC 123/2006, Anexos I a V, compilada até 22/10/2026 (Senado): <https://legis.senado.leg.br/norma/572878/publicacao/34621013>
- LC 214/2025, Anexos XVIII a XXII (os Anexos I a V do Simples de 2027 e 2028, com CBS e IBS):
  <https://legis.senado.leg.br/norma/40180341/publicacao/40181079> (XVIII),
  [40181111](https://legis.senado.leg.br/norma/40180341/publicacao/40181111) (XIX),
  [40181117](https://legis.senado.leg.br/norma/40180341/publicacao/40181117) (XX),
  [40181123](https://legis.senado.leg.br/norma/40180341/publicacao/40181123) (XXI),
  [40181129](https://legis.senado.leg.br/norma/40180341/publicacao/40181129) (XXII)
- LC 227/2026, que corrige os Anexos XX e XXI da LC 214: <https://legis.senado.leg.br/norma/42042119/publicacao/42256084>
- Res. CGSN 196/2026, art. 3º (Anexos I a V da Res. 140 para 2027 e 2028), no DOU:
  <https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-196-de-16-de-novembro-de-2026-745832719>
- Res. CGSN 199/2026 (novo Anexo V e Anexo I de 2029), no DOU:
  <https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-199-de-18-de-dezembro-de-2026-752249777>
- Res. CGSN 200/2026 (DOU de 29/12/2026), nova: <https://www.in.gov.br/web/dou/-/resolucao-cgsn-n-200-de-28-de-dezembro-de-2026-753087811>
- Busca do DOU por "Resolução CGSN" (lista das resoluções recentes: 194 a 200 e a Portaria CGSN 59); Res. 197 (regimento
  interno) e 198 (MEI: limite de R$ 110.000 e 2 empregados) abertas, sem tabela de partilha.

**Não abriu:** Planalto (a rede recusa), as normas da Receita (a página do ato 92278, Res. 140 consolidada, é um
aplicativo que não traz o texto sem navegador) e a lista de resoluções do Portal do Simples (só o menu). A Res. 140
consolidada não foi lida: os Anexos de 2027 vieram da Res. 196 e da LC 214, que dizem a mesma coisa.

**Células conferidas:**

| Tabela | Células | Resultado |
|---|---|---|
| 2026 (LC 123, Anexos I a V): nominal e parcela das 6 faixas | 60 | Iguais no motor e no revisor |
| 2026: repartição por tributo, 6 faixas × 5 anexos | 180 | Iguais no motor e no revisor; notas do ISS no teto (5ª faixa dos Anexos III e IV) lidas |
| 2027 e 2028 (Res. 196 e 199; LC 214, Anexos XVIII a XXII; LC 227): nominal, parcela e repartição | 240 | Motor 240 de 240 iguais; revisor 216 de 216 |
| Anexo I de 2029 (Res. 199, art. 2º): 6ª faixa | 1 | 19,00%, como a conta (sem a redução de 2027 e 2028) |

**Diferenças achadas e corrigidas** (motor e revisor, com teste que cita anexo, faixa e coluna):

| O que | Texto | Antes | Agora | Exemplo |
|---|---|---|---|---|
| 6ª faixa de 2027 e 2028, IBS | Célula "-" em todos os anexos (Res. 196, art. 3º; LC 214, Anexos XVIII a XXII) | Regra 22 usava CBS + IBS = Cofins + PIS (Anexo I 34,40%; V8: CBS 34,02% + IBS 0,38%) | Só a CBS: I 34,02%, II 25,22%, III 19,29%, IV 24,70%, V 19,78% | Anexo I, RBT12 R$ 4,2 milhões, 2027: CBS no DAS de 12 meses de R$ 143.035,20 para **R$ 141.455,16** (R$ 1.580,04 a menos de crédito possível ao cliente) |
| Fatia com ISS no teto de 5% | LC 123, art. 18, § 1º-B, I; notas dos Anexos III e IV | A simulação usava a fatia cheia | A sobra do ISS vai em proporção aos outros tributos, como no DAS separado (regra 32) | Anexo III, RBT12 R$ 3 milhões, 2027: CBS + IBS no DAS de R$ 78.680,16 para **R$ 83.128,06** (fatia 16,48%) |
| Janeiro e fevereiro de 2027 | Res. 200/2026, art. 1º, § 1º, III: suspende de 1º/01 a 28/02/2027 os Anexos XVIII a XXIII da LC 214 e mantém "o enquadramento das receitas nos Anexos I a V" e "a repartição dos tributos" de 31/12/2026 | 6ª faixa 0,1 ponto menor desde 01/2027 | Tabela de 2026 inteira em 01 e 02/2027; a menor de 03/2027 a 12/2028 | Anexo I, 6ª faixa, R$ 350 mil no mês de 01/2027: DAS de R$ 34.650,00 para **R$ 35.000,00** |

Da 1ª à 5ª faixa, a soma CBS + IBS de 2027 é igual a Cofins + PIS de 2026 célula a célula, e as outras colunas não
mudam: o DAS e a divisão por tributo de hoje continuam certos nessas faixas.

**Achado e não corrigido aqui** (fora da tabela de partilha; confirmar com o contador): a Res. 200/2026 também
suspende em janeiro e fevereiro de 2027 a janela nova do RBT12 (regra 19, § 1º, IV: arts. 21, 22 e 26 da Res. 140) e
a segregação e cobrança de IBS e CBS no DAS, o que inclui o R$ 1,00 de CBS + IBS do DAS-MEI (regra 60). Não
suspende a extinção do regime de caixa, a opção pelo Simples de setembro, a opção pelo regime regular de IBS e CBS
nem o sublimite único. A conta ainda usa a janela nova e o R$ 1,00 desde 01/2027.

**Revisor:** 15 casos novos (396 a 410, "partilha 2027": todos os anexos, faixas 1 a 6 e o ISS no teto), que
comparam a fatia e o valor da simulação com o servidor; casos 374 e 375 (6ª faixa em 01/2027) passaram a esperar a
tabela de 2026.

## Depois da conferência

1. Cada regra marcada como diferente vira uma linha na tabela de divergências do
   [acompanhamento](acompanhamento.md), com o exemplo do escritório.
2. Antes de mudar o código, a regra do escritório entra como teste automático.
3. Regras que variam de escritório para escritório (prazos, contas transitórias, feriados
   locais) passam a ser configuração, não código.
