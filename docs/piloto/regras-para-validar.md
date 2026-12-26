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
| 7 | Cada categoria do cliente vira uma conta analítica dentro do grupo da DRE dela. O grupo é sugerido por palavras do nome (ex.: "tarifa", "juros", "IOF" → despesas financeiras; "CMV", "insumo", "compra" → custos; "Simples", "DAS", "ISS", "ICMS" → deduções) e **a classificação manual do contador sempre prevalece**. (`motor/src/classificar.rs`) | |

## Extrato e conciliação

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 8 | Sugestão de par extrato × lançamento por pontos (0 a 100): valor exato **50** (diferença até 1%: 30; até 5%: 10); data a até 3 dias **30** (até 10 dias: 20; até 30: 5); nome da contraparte na descrição do extrato **20**. Só aparece a partir de **50 pontos**, e a equipe confirma. (`dados/src/higiene.rs`) | |
| 9 | **Transferência entre contas:** crédito numa conta e débito do mesmo valor noutra, a até 3 dias, não é receita nem despesa; o agente avisa e não propõe ajuste. (`dados/src/ajustes.rs`) | |
| 10 | Palavras do extrato → categoria, quando o cliente não tem histórico parecido: "tarifa", "pacote serv", "cesta", "manutenção conta", "anuidade" → **Tarifas bancárias**; "IOF" → **IOF**; "juros", "encargo", "mora" → **Juros e encargos**; "rendimento", "remuneração", "rentab" → **Rendimentos de aplicações**. Sem categoria possível, o agente não propõe. | |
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
| 17 | Prazos das conferências automáticas, em dia útil do mês seguinte: fontes em dia **1º**; duplicidades e categorias **2º**; plano de contas, conciliação e qualidade dos dados **3º**; balancete, papéis e pendências com o cliente **4º**; fechamento gerado e revisado **5º**. Itens manuais do modelo: folha e encargos **3º**, guias de impostos **4º**, provisões (férias, 13º, depreciação) **4º**. O sócio edita o modelo. (`dados/src/checklist.rs`) | |
| 18 | **Papel de trabalho:** saldo contábil = saldo do documento + itens de conciliação + diferença não explicada. Documento automático para bancos (extrato) e para Clientes e Fornecedores (títulos em aberto); nas demais contas a equipe informa. **Preparado e revisado por pessoas diferentes**; se um número muda depois da assinatura, o papel volta a pedir assinatura. (`dados/src/papeis.rs`) | |

## Impostos e oportunidades (estimativas para planejar, não apuração)

| # | Regra de hoje | Confere? Como fazemos aqui |
|---|---|---|
| 19 | **DAS estimado:** tabelas da LC 123/2006 com a LC 155/2016; alíquota efetiva = (RBT12 × nominal − parcela a deduzir) ÷ RBT12. **Fator R** ≥ 28% leva as atividades do Anexo V para o III. Toda a receita num anexo só; a conta com as receitas separadas é o item 32. **Não trata** o sublimite estadual de R$ 3,6 milhões. O valor oficial é o do PGDAS-D. (`motor/src/simples.rs`) | |
| 20 | **Oportunidade de fator R:** quanto o DAS cai no Anexo III menos o INSS de **11%** do pró-labore extra (sem teto, conservador) e **sem** o IRPF do sócio. Folga abaixo de 30% vira risco. Só aparece acima de **R$ 1.000 por ano**. (`motor/src/oportunidades.rs`) | |
| 21 | **Despesa acima do padrão:** alta de **20% ou mais** em 2 ou 3 dos últimos 3 meses contra a mediana dos 9 anteriores, com excesso anual de pelo menos **R$ 2.000**. Gasto pontual: um mês só, a partir de **R$ 1.000**. Recebíveis vencidos: a partir de **R$ 500**. | |
| 22 | **Reforma (Simples):** a fatia de CBS + IBS dentro do DAS é a fatia de Cofins + PIS/Pasep da partilha atual; em 2027, CBS de 10,4% e IBS de 0,1% por fora, com crédito ao cliente empresa limitado ao pago no DAS quando fica dentro. (`motor/src/reforma.rs`) | |
| 23 | **Decisão de março de 2027:** comprador com CNPJ ou forma jurídica no nome (Ltda, ME, EPP, S.A., Eireli, SLU) toma crédito; CPF, consumidor final e **condomínio** não (o condomínio pode optar por ser contribuinte: conferir); o resto entra como faixa. O semestre é metade da conta de 12 meses. Janelas: março (1º a 31) para julho a dezembro; setembro para janeiro a junho. | |
| 24 | **Calculadora pública, leitura das notas:** venda = itens com CFOP 5, 6 e 7.1xx (menos transferência entre filiais, x.151 a x.156), x.401/402/403/405, combustíveis (x.651 a x.656 e x.667), remessa com fim específico de exportação (x.501/502) e x.933 das notas emitidas pela empresa, e o valor do serviço da NFS-e (menos o desconto incondicionado). Valor do item = produtos − desconto + frete + seguro + outras despesas (IPI e ICMS-ST fora). Devolução (x.2xx, x.410/411, x.503/504 e x.660 a x.662) abate a venda daquele comprador ou a compra daquele fornecedor. Compra = nota em que a empresa é destinatária (venda do fornecedor) e nota de entrada emitida por ela (1, 2 e 3.1xx, 1.401/403/406/407). Ficam fora: canceladas (com o XML do evento junto), homologação, não autorizadas, repetidas (mesma chave) e operações sem venda (remessa, transferência, bonificação). NFC-e sem destinatário = consumidor final. Quem só emitiu venda a outras empresas da lista é tratado como fornecedor. Item com `indTot` = 0 (não compõe o total de produtos, como o serviço da NF-e conjugada) conta como venda pelo CFOP. (`site/decisao-de-marco/notas.js`) | |
| 25 | **Calculadora pública, totais:** 12 meses até o último mês com nota de venda; com menos meses, média × 12. O RBT12 do PGDAS-D, quando digitado, prevalece sobre a soma das notas. Sem notas de compra, compras = 0 (aviso na tela). Anexo sugerido: III para quem só emite NFS-e, II se mais da metade da venda é de produção própria (CFOP 5/6.101 e 5/6.401), I nos demais; o contador confirma. Serviços tomados sem NFS-e, aluguel e energia não entram nas compras. (`motor/src/reforma.rs`, `calcular_carteira`) | |

| 26 | **Diagnóstico do cliente, textos da decisão da janela:** optar por fora → "Autorizar o escritório a fazer a opção no Portal do Simples Nacional" dentro da janela; avaliar com os clientes → conversar com os clientes empresa sobre o preço, porque eles ganham o crédito; ficar no DAS → nada a fazer na janela; confirmar as vendas → informar quais compradores sem identificação são empresas. O valor em destaque é a economia no semestre, o crédito dos clientes empresa (avaliar) ou o que optar custaria a mais, "evitados ficando no DAS". **Plano de ação:** o que é urgente primeiro (cobrar vencidos, caixa no vermelho: "agora"), depois a janela, o pró-labore ("a partir do próximo mês"), despesas ("neste mês") e, por último, ficar no DAS e manter o fator R. | ☐ Sim ☐ Não: |
| 27 | **Transição de dezembro de 2026** (Lucro Presumido e Real; `motor/src/transicao.rs`): dezembro é o último mês de PIS/Cofins. Último PIS/Cofins: **3,65%** da receita (cumulativo) ou **9,25%** da receita menos 9,25% das compras com crédito (não cumulativo). Saldo credor: só o crédito que o débito do mês não consome soma ao saldo; o acumulado vem da EFD-Contribuições, para compensação ou ressarcimento na transição (LC 214/2025). Retenção nas notas de serviço a empresas: de **4,65%** para **1%** (só a CSLL) em 2027. CBS de janeiro: receita × **10,4%** menos compras com crédito × 10,4%, sem o IBS de 0,1%. Compras com crédito = custos e despesas sem folha, impostos e financeiras. Base: o próprio mês depois que termina; antes, a média dos 3 meses anteriores. | ☐ Sim ☐ Não: |
| 28 | **Exportação para o Domínio** (`motor/src/dominio.rs`): arquivo no leiaute "Domínio Sistemas com Separador": `\|0000\|CNPJ\|` e, para cada par débito/crédito, `\|6000\|X\|\|\|\|` + `\|6100\|data\|código reduzido do débito\|código reduzido do crédito\|valor com vírgula\|\|histórico sem acento\|\|\|\|`, CRLF. Lançamento com várias partidas vira vários pares (cada conta fica com o mesmo débito e crédito). Ficam fora: saldos de abertura (o saldo já existe no Domínio) e pares que caem no mesmo código dos dois lados. Só sai mês com fechamento revisado. **Conferir na primeira importação**, numa empresa de teste do Domínio do escritório: o arquivo entra sem erro, o total importado bate com o da tela e o histórico aparece certo. Leiaute tirado de implementações abertas (o suporte do Domínio não abriu daqui). | ☐ Sim ☐ Não: |
| 29 | **Calculadora pública, NFS-e de cada leiaute** (`site/decisao-de-marco/notas.js`, conferido com 1.054 XML públicos): lê o padrão nacional, ABRASF 1.0 e 2.x (GISS, Betha, Ginfes, ISSNet, Thema, Goiânia, Nota Carioca por SOAP), São Paulo/Bauru e IPM. **Valor:** nacional e ABRASF = valor do serviço − desconto incondicionado; São Paulo = `ValorServicos`; IPM = `valor_total` − `valor_desconto`. Nota sem o campo do valor fica de fora com aviso (não entra como R$ 0). **Substituída** (ABRASF `NfseSubstituicao`, ou apontada na substituta por `NfseSubstituida`; nacional `chSubstda` ou evento 105102) sai e a substituta conta. **Cancelada:** `NfseCancelamento`, evento 101101, São Paulo `StatusNFe` C, IPM com situação "cancelada" ou "substituída", e `DescricaoCancelamento` preenchida (provedor Centi, visto em um só arquivo: confirmar). A mesma nota baixada no portal nacional e no da prefeitura conta uma vez (chave nacional de 50 dígitos). **Não contam:** DPS ou RPS sem a NFS-e emitida, CT-e e MDF-e (o resumo pede as vendas da transportadora pela planilha) e o leiaute antigo da DSF (Campinas), que não traz o CNPJ do prestador em cada nota. | |
| 30 | **CNPJ alfanumérico** (`motor/src/util.rs`): emitido desde 31/07/2026 só para inscrições novas; 12 posições com letras ou números e 2 dígitos verificadores (módulo 11 com o valor ASCII − 48). O cadastro avisa quando o dígito não bate, mas não impede. No arquivo do Domínio (item 28) o CNPJ sai com as letras: **conferir na primeira importação de uma empresa assim**. | |
| 31 | **Notas fiscais × receita, no app** (`motor/src/fiscal.rs`, tela Notas fiscais): a venda de cada nota segue o item 24 e só contam as notas autorizadas em que o CNPJ do cliente aparece (matriz e filiais têm a mesma raiz); cancelada, substituída, de homologação e de outra empresa ficam de fora, com a contagem na tela. O cancelamento vale mesmo se o arquivo do evento chegar antes da nota. **Ligação com a receita bruta lançada:** (1) número da nota no documento do lançamento, ou na descrição quando ela cita nota, somando as parcelas; (2) mesmo valor ao centavo e até **5 dias** de distância, com o mesmo comprador ou comprador desconhecido; (3) cupons somados no dia; (4) cupons somados no mês. Nota lançada em outro mês (até **100 dias**) não é pendência: aparece como linha da conta. A conferência de cada leitura aponta, nos últimos **3 meses**, nota sem receita e receita de nota cancelada. | |
| 32 | **DAS com as receitas separadas** (`motor/src/segregacao.rs`; LC 123/2006, art. 18, e Res. CGSN 140/2018, art. 25). Repartição dos Anexos I a V da LC 155/2016, com o ISS limitado a 5% da receita. **Sai o ICMS:** revenda com CSOSN 500 (ou CST 60 e 61). **Saem PIS e Cofins:** revenda com CST 04 ou 05, e bebida fria no varejo com CST 06 (Lei 13.097/2015, art. 28; SC Disit/SRRF07 7.010/2018). CST 06 dos outros produtos (cesta básica) **não** sai. **Sai o ISS:** serviço com ISS retido. **Exportação** (CFOP 7.xxx, x.501, x.502): saem PIS, Cofins, IPI e ICMS. **Anexos:** produção própria no II (padaria, restaurante e outros que preparam no local ficam no I), serviço no III se a empresa é do I ou II, o resto no I; mesma RBT12 para todos. Produto com NCM da lista do monofásico e CST comum fica **fora do valor**, como a conferir. | |
| 33 | **DAS possivelmente pago a mais:** DAS lançado no mês (ou no mês escrito na descrição, "DAS 10/2026") menos a conta do item 32, limitado aos tributos que saíram; até **1%** acima é arredondamento, e mês com DAS mais de **10%** acima da conta cheia fica fora do valor, a conferir (guia em dobro, multa ou receita que falta). Supõe regime de **competência**; no de caixa, conferir mês a mês. Soma os meses com nota dos últimos **5 anos**; aparece nas oportunidades a partir de **R$ 200**. PIS e Cofins: devolução na Receita Federal; ICMS: no Estado; ISS: no município. PIS e Cofins separados só até **dezembro de 2026** (a CBS entra em 2027; as regras novas da Res. CGSN 190/2026 ainda não estão na conta). Bebida servida junto com refeição tem entendimento divergente: conferir caso a caso. | |

Itens 19 a 27 também precisam de um especialista tributário antes de virar recomendação ao
cliente. O prazo de guarda dos dados (5 anos) é com o advogado, no termo do piloto.

## Depois da conferência

1. Cada regra marcada como diferente vira uma linha na tabela de divergências do
   [acompanhamento](acompanhamento.md), com o exemplo do escritório.
2. Antes de mudar o código, a regra do escritório entra como teste automático.
3. Regras que variam de escritório para escritório (prazos, contas transitórias, feriados
   locais) passam a ser configuração, não código.
