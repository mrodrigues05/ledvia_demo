//! Catálogo das fórmulas do motor. É a fonte que a tela "Como calculamos" e o
//! documento mostram: cada número da Ledvia sai de uma destas contas, feitas
//! em SQL e Rust. A IA não calcula; ela lê os resultados e explica.
//!
//! Ao mudar uma conta no código, atualize a entrada correspondente aqui. O
//! teste `codigo_aponta_para_funcoes_existentes` confere que cada referência
//! de código existe no arquivo indicado.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Formula {
    pub id: &'static str,
    pub grupo: &'static str,
    pub nome: &'static str,
    /// A conta, em notação legível.
    pub formula: &'static str,
    /// Premissas e regras de borda, em português simples.
    pub detalhes: &'static str,
    /// Onde a conta está no código: `arquivo::função`.
    pub codigo: &'static str,
}

pub const FORMULAS: &[Formula] = &[
    // ── Base de tudo ───────────────────────────────────────────────────
    Formula {
        id: "centavos",
        grupo: "Base dos números",
        nome: "Dinheiro em centavos exatos",
        formula: "Σ valores = (Σ arredonda(valor × 100)) ÷ 100, com a soma feita em inteiros",
        detalhes: "Cada valor é gravado arredondado ao centavo e todas as somas de dinheiro (agregado mensal, DRE, caixa, vencidos, saldos) são feitas em centavos inteiros. Inteiro não acumula erro, então o total de 1 milhão de lançamentos é exato ao centavo. A conversão para reais acontece só na hora de mostrar.",
        codigo: "dados/src/agregado.rs::reconstruir",
    },
    // ── DRE e resultado ────────────────────────────────────────────────
    Formula {
        id: "receita",
        grupo: "Resultado (competência)",
        nome: "Receita do mês",
        formula: "Σ valor dos lançamentos de receita com data de competência no mês",
        detalhes: "Ignora cancelados e o grupo não operacional (transferências, aportes, empréstimos). Valores sempre positivos; o sentido vem do tipo.",
        codigo: "dados/src/metricas.rs::receita_despesa",
    },
    Formula {
        id: "despesa",
        grupo: "Resultado (competência)",
        nome: "Despesa do mês",
        formula: "Σ valor dos lançamentos de despesa com data de competência no mês",
        detalhes: "Mesmas exclusões da receita.",
        codigo: "dados/src/metricas.rs::receita_despesa",
    },
    Formula {
        id: "resultado",
        grupo: "Resultado (competência)",
        nome: "Resultado",
        formula: "Receita − Despesa",
        detalhes: "Arredondado a 2 casas.",
        codigo: "dados/src/metricas.rs::resumo",
    },
    Formula {
        id: "margem",
        grupo: "Resultado (competência)",
        nome: "Margem (líquida)",
        formula: "Resultado ÷ Receita",
        detalhes: "Calculada com seis casas e mostrada com uma (0,035451 = 3,5%). Receita zero → 0.",
        codigo: "motor/src/metricas.rs::fracao",
    },
    Formula {
        id: "dre_grupo",
        grupo: "Resultado (competência)",
        nome: "DRE por grupo",
        formula: "Σ valor por grupo da DRE da categoria (receita bruta, deduções, custos, despesas operacionais, financeiras, impostos sobre o lucro, outras)",
        detalhes: "Lançamento sem categoria entra como “não classificado”, separado por tipo. O estorno (lançamento de sinal contrário ao da conta) abate a linha: devolução lançada em Vendas diminui a receita bruta. O grupo vem do plano de contas do cliente, editável pelo contador.",
        codigo: "dados/src/metricas.rs::dre_mes",
    },
    Formula {
        id: "variacao",
        grupo: "Resultado (competência)",
        nome: "Variação contra o mês anterior",
        formula: "(Atual − Anterior) ÷ |Anterior|",
        detalhes: "Sem valor quando o mês anterior é zero (não existe variação de zero).",
        codigo: "motor/src/metricas.rs::variacao",
    },
    // ── Caixa ──────────────────────────────────────────────────────────
    Formula {
        id: "caixa_mes",
        grupo: "Caixa",
        nome: "Entradas e saídas de caixa",
        formula: "Σ valor pago (ou valor do título) dos lançamentos quitados com data de pagamento no mês, por tipo, menos a transferência entre contas da empresa",
        detalhes: "Regime de caixa: conta a data em que o dinheiro entrou ou saiu, não a competência. Transferência: conta fora do resultado com \"transferência\" no nome; sai das entradas e das saídas até onde as duas pontas aparecem no mês, então o saldo não muda.",
        codigo: "dados/src/metricas.rs::caixa",
    },
    Formula {
        id: "saldo_bancario",
        grupo: "Caixa",
        nome: "Saldo bancário no fim do mês",
        formula: "Σ saldo inicial das contas + Σ créditos − Σ débitos do extrato até o fim do mês",
        detalhes: "Calculado uma vez e acumulado mês a mês. Saldo negativo vira achado crítico: ou há limite em uso, ou faltam extratos ou saldo inicial.",
        codigo: "dados/src/fpa.rs::saldos_fim_de_mes",
    },
    Formula {
        id: "vencidos",
        grupo: "Caixa",
        nome: "Vencidos a receber / a pagar",
        formula: "Σ valor dos títulos em aberto na data de referência com vencimento anterior a ela",
        detalhes: "“Em aberto na data” = nunca pago, ou pago depois da data. Cancelados ficam de fora.",
        codigo: "dados/src/metricas.rs::vencidos",
    },
    // ── FP&A ───────────────────────────────────────────────────────────
    Formula {
        id: "orcado",
        grupo: "FP&A",
        nome: "Orçado (referência)",
        formula: "Orçamento salvo do mês; sem ele, média de cada grupo nos 3 meses anteriores",
        detalhes: "A tela informa qual das duas origens foi usada.",
        codigo: "motor/src/fpa.rs::montar",
    },
    Formula {
        id: "desvio",
        grupo: "FP&A",
        nome: "Desvio e efeito",
        formula: "Desvio = Realizado − Orçado; Desvio % = Desvio ÷ |Orçado|",
        detalhes: "Efeito favorável quando a receita fica acima ou a despesa abaixo do orçado. Desvios abaixo de 2% são neutros.",
        codigo: "motor/src/fpa.rs::montar",
    },
    Formula {
        id: "projecao",
        grupo: "FP&A",
        nome: "Projeção de 3 meses",
        formula: "Base = (3·m₀ + 2·m₋₁ + 1·m₋₂) ÷ 6; Projeção(k) = Base + 0,5 · inclinação · k",
        detalhes: "Inclinação = regressão linear dos últimos 6 meses. Valores projetados nunca ficam negativos. Feita separadamente para receita e despesa.",
        codigo: "motor/src/fpa.rs::projetar",
    },
    Formula {
        id: "sazonalidade",
        grupo: "FP&A",
        nome: "Sazonalidade (24+ meses)",
        formula: "Índice(mês) = média do mês no histórico ÷ média geral; Projeção sazonal = Projeção(série ÷ índice) · índice do mês projetado",
        detalhes: "Só entra com 24 meses ou mais de histórico (cada mês do calendário visto ao menos duas vezes) e média positiva. Sem isso, vale a projeção simples.",
        codigo: "motor/src/fpa.rs::projetar_sazonal",
    },
    Formula {
        id: "realizado_revisado",
        grupo: "FP&A",
        nome: "Realizado do mês",
        formula: "Fechamento revisado ? DRE congelada do fechamento : DRE atual da base",
        detalhes: "Depois que o contador revisa o fechamento, o orçado x realizado do FP&A usa os números dele, mesmo que a base mude depois. Reabrir o fechamento volta para a base.",
        codigo: "dados/src/fpa.rs::realizado_revisado",
    },
    Formula {
        id: "orcamento_planilha",
        grupo: "FP&A",
        nome: "Orçamento importado",
        formula: "Orçado(mês, grupo) = Σ valores da planilha para o mês e o grupo",
        detalhes: "Aceita CSV ou Excel em formato longo (competência, grupo, valor) ou largo (grupo + um mês por coluna). Cada mês presente substitui o orçamento anterior daquele mês. Linhas 'Total' são ignoradas.",
        codigo: "dados/src/fpa.rs::importar_orcamento",
    },
    Formula {
        id: "faixa",
        grupo: "FP&A",
        nome: "Faixa de incerteza",
        formula: "σ dos resíduos da série de resultado × (1 + 0,25·k)",
        detalhes: "k = meses à frente. Usa o resultado (e não receita e despesa somadas) porque as duas andam juntas.",
        codigo: "motor/src/fpa.rs::projetar",
    },
    Formula {
        id: "caixa_projetado",
        grupo: "FP&A",
        nome: "Caixa projetado",
        formula: "Saldo bancário atual + Σ resultados projetados até o mês",
        detalhes: "Supõe que o resultado vira caixa no próprio mês (aproximação; prazos de recebimento e pagamento ficam nos indicadores).",
        codigo: "motor/src/fpa.rs::montar",
    },
    Formula {
        id: "margem_bruta",
        grupo: "FP&A",
        nome: "Margem bruta",
        formula: "(Receita líquida − Custos) ÷ Receita líquida; Receita líquida = Receita bruta − Deduções",
        detalhes: "Média mensal dos últimos 3 meses.",
        codigo: "motor/src/fpa.rs::montar",
    },
    Formula {
        id: "ponto_equilibrio",
        grupo: "FP&A",
        nome: "Ponto de equilíbrio",
        formula: "Despesas fixas ÷ Margem de contribuição; MC = (Receita bruta − Deduções − Custos) ÷ Receita bruta",
        detalhes: "Despesas fixas = operacionais + financeiras + outras + não classificadas. Média dos últimos 3 meses. Sem valor se a MC não for positiva.",
        codigo: "motor/src/fpa.rs::montar",
    },
    Formula {
        id: "folga",
        grupo: "FP&A",
        nome: "Folga até o equilíbrio",
        formula: "(Receita bruta média − Ponto de equilíbrio) ÷ Ponto de equilíbrio",
        detalhes: "Positiva = a empresa vende acima do mínimo para empatar.",
        codigo: "motor/src/fpa.rs::montar",
    },
    Formula {
        id: "prazos",
        grupo: "FP&A",
        nome: "Prazo médio de recebimento / pagamento",
        formula: "Em aberto no fim do mês ÷ (Receita ou Despesa média dos últimos 3 meses ÷ 30)",
        detalhes: "Em dias, arredondado. Recebimento bem acima do pagamento vira achado de atenção.",
        codigo: "motor/src/fpa.rs::montar",
    },
    Formula {
        id: "crescimento",
        grupo: "FP&A",
        nome: "Crescimento da receita",
        formula: "(Σ receita dos últimos 3 meses − Σ dos 3 anteriores) ÷ Σ dos 3 anteriores",
        detalhes: "Precisa de 6 meses de histórico.",
        codigo: "motor/src/fpa.rs::montar",
    },
    Formula {
        id: "runway",
        grupo: "FP&A",
        nome: "Fôlego de caixa (runway)",
        formula: "Saldo bancário ÷ |Resultado médio mensal|",
        detalhes: "Só existe quando o resultado médio é negativo e o saldo é positivo. Em meses, 1 casa.",
        codigo: "motor/src/fpa.rs::montar",
    },
    // ── Qualidade ──────────────────────────────────────────────────────
    Formula {
        id: "duplicidades",
        grupo: "Qualidade dos dados",
        nome: "Duplicidades suspeitas",
        formula: "Σ (n − 1) dos grupos de lançamentos com mesmo tipo, valor, competência e contraparte",
        detalhes: "Suspeita, não certeza: o contador confirma.",
        codigo: "dados/src/metricas.rs::duplicidades",
    },
    Formula {
        id: "conciliacao",
        grupo: "Qualidade dos dados",
        nome: "Movimentos não conciliados",
        formula: "Contagem de movimentos do extrato sem lançamento correspondente",
        detalhes: "Conciliação automática: mesmo valor, mesmo sentido e data próxima.",
        codigo: "dados/src/metricas.rs::nao_conciliados",
    },
    // ── Contas pedidas pela IA ─────────────────────────────────────────
    Formula {
        id: "calculadora",
        grupo: "Contas pedidas pela IA",
        nome: "Calculadora do motor",
        formula: "+ − × ÷, parênteses e soma, media, min, max, abs, arred, variacao, participacao",
        detalhes: "Quando a IA precisa de uma conta que nenhuma ferramenta trouxe pronta, ela envia a expressão e o Rust calcula. Depois, cada número da resposta é conferido contra os resultados do motor.",
        codigo: "motor/src/calculadora.rs::avaliar",
    },
    Formula {
        id: "carteira_sinais",
        grupo: "Carteira do escritório",
        nome: "Sinais e prioridade",
        formula: "Prioridade = 3 · (sinais críticos) + 1 · (sinais de atenção)",
        detalhes: "Crítico: prejuízo no mês; vencidos a receber acima de 30% da receita; fonte com erro. Atenção: margem abaixo de 5%; vencidos acima de 10% da receita; fonte desatualizada; fechamento não gerado ou não revisado; pendências de dados.",
        codigo: "motor/src/carteira.rs::sinais",
    },
    // ── Higiene dos dados (sugestões com aprovação) ─────────────────────
    Formula {
        id: "sugestao_categoria",
        grupo: "Higiene dos dados",
        nome: "Sugestão de categoria",
        formula: "Categoria mais frequente no histórico da mesma contraparte (ou, sem contraparte, das duas primeiras palavras da descrição); confiança = lançamentos nessa categoria ÷ histórico",
        detalhes: "Só sugere com pelo menos 2 lançamentos de histórico e confiança de 60% ou mais. Nada é aplicado sem o aceite do escritório; a categoria aceita fica marcada como manual e a sincronização seguinte não a desfaz.",
        codigo: "dados/src/higiene.rs::sugestoes_categoria",
    },
    Formula {
        id: "sugestao_conciliacao",
        grupo: "Higiene dos dados",
        nome: "Sugestão de conciliação",
        formula: "Pontos = valor (exato 50 · até 1% 30 · até 5% 10) + data do pagamento (até 3 dias 30 · até 10 dias 20 · até 30 dias 5) + contraparte citada no extrato 20",
        detalhes: "Só entram lançamentos quitados do mesmo sentido (crédito ↔ receita, débito ↔ despesa) ainda não ligados; aparecem os 3 melhores com 50 pontos ou mais. A conciliação automática continua exigindo valor exato e até 3 dias. Um par desfeito pelo escritório não volta a ser ligado.",
        codigo: "dados/src/higiene.rs::pontuar",
    },
    // ── Diferenciais: rastreio, ponte, impostos e cenários ────────────
    Formula {
        id: "recibo",
        grupo: "Rastreio dos números",
        nome: "Número com recibo",
        formula: "Total do grupo = Σ lançamentos do grupo na competência (em centavos), conferido contra o número da DRE",
        detalhes: "Todo número da DRE abre a lista dos lançamentos que o compõem, somados de novo direto da base padronizada. Se a soma direta não bater com o agregado mensal, o recibo mostra que não confere. Cada lançamento leva até o registro bruto exatamente como veio da fonte (ERP, planilha, extrato).",
        codigo: "dados/src/recibo.rs::recibo",
    },
    Formula {
        id: "ponte",
        grupo: "Rastreio dos números",
        nome: "Ponte do resultado",
        formula: "Resultado atual = resultado anterior + Σ (contribuição do grupo no mês − contribuição no mês anterior)",
        detalhes: "Cada grupo da DRE contribui com sinal (receitas +, custos e despesas −). O efeito de um grupo é quanto sua contribuição mudou de um mês para o outro; a soma dos efeitos fecha exatamente a diferença dos resultados, ao centavo.",
        codigo: "motor/src/ponte.rs::montar",
    },
    Formula {
        id: "simples_das",
        grupo: "Impostos (estimativa)",
        nome: "DAS do Simples Nacional",
        formula: "Alíquota efetiva = (RBT12 × alíquota nominal − parcela a deduzir) ÷ RBT12; DAS = receita bruta do mês × alíquota efetiva",
        detalhes: "Tabelas dos Anexos I a V da LC 123/2006 com a redação da LC 155/2016. RBT12 = receita bruta dos 12 meses anteriores ao mês de apuração ou, de janeiro de 2027 em diante, anteriores ao mês anterior (Resolução CGSN 190/2026, a confirmar). Em início de atividade, média dos meses × 12; em 2027, 1ª faixa no 1º e no 2º mês. A alíquota não é arredondada: só o DAS vai ao centavo. Acima de R$ 4,8 milhões não há estimativa. É estimativa gerencial a partir da receita lançada, com toda a receita num anexo só: a conta com as receitas separadas é outra fórmula. De 2027 em diante a conta segue com essas tabelas: as de 2027 (Resolução CGSN 196/2026, alterada pela 199/2026) não foram conferidas no texto oficial; pelas fontes secundárias, o total só muda na 6ª faixa (0,1 ponto a menos em 2027 e 2028), o que a tela avisa. Não trata o sublimite de ICMS/ISS e não substitui o PGDAS-D.",
        codigo: "motor/src/simples.rs::aliquota_efetiva",
    },
    Formula {
        id: "fator_r",
        grupo: "Impostos (estimativa)",
        nome: "Fator R",
        formula: "Fator R = folha de salários dos 12 meses (salários, pró-labore, encargos) ÷ RBT12, cortado em duas casas sem arredondar; ≥ 28% → Anexo III, abaixo → Anexo V",
        detalhes: "Só para atividades sujeitas ao fator R (marcado no cliente). A folha vem das categorias de pessoal dos mesmos 12 meses do RBT12 ou do valor informado pelo escritório. No primeiro mês, folha e receita do próprio mês. Folha sem receita: 28%; receita sem folha: 1%.",
        codigo: "motor/src/simples.rs::calcular",
    },
    Formula {
        id: "simulacao",
        grupo: "Cenários",
        nome: "Simulação \"e se\"",
        formula: "Grupo simulado = grupo do mês × (1 + variação) + valor; receita ±x% move deduções e custos na mesma proporção (se marcado)",
        detalhes: "Parte da DRE real do mês. Os ajustes são aplicados pelo motor, em centavos; o DAS do cenário usa a mesma alíquota efetiva do mês. A IA pode pedir uma simulação e explicar o resultado, mas não projeta valores por conta própria.",
        codigo: "motor/src/simulacao.rs::simular",
    },
    Formula {
        id: "ponto_equilibrio_cenario",
        grupo: "Cenários",
        nome: "Ponto de equilíbrio do cenário",
        formula: "Receita de equilíbrio = (despesas fixas − outras receitas) ÷ margem de contribuição; MC = 1 − (deduções + custos) ÷ receita bruta",
        detalhes: "Deduções e custos são tratados como variáveis; despesas operacionais, financeiras e impostos sobre o lucro, como fixos. Sem margem de contribuição positiva, não há ponto de equilíbrio.",
        codigo: "motor/src/simulacao.rs::simular",
    },
    // ── Oportunidades da carteira ──────────────────────────────────────
    Formula {
        id: "oportunidade_fator_r",
        grupo: "Oportunidades da carteira",
        nome: "Economia com o fator R",
        formula: "economia = RBT12 × (efetiva Anexo V − efetiva Anexo III) − 11% × (28% × RBT12 − folha 12 meses)",
        detalhes: "Para empresa do Simples sujeita ao fator R com folha abaixo de 28% da receita: quanto o DAS de 12 meses cai no Anexo III, menos o INSS do sócio sobre o pró-labore extra (sem o teto, conservador; não inclui o IRPF nem os 10% retidos sobre lucros acima de R$ 50 mil por mês por sócio, da Lei 15.270/2025, que mudam a troca entre lucro e pró-labore e aparecem só como premissa). A folha que falta é arredondada para cima, para o fator chegar a 28%. Só aparece acima de R$ 1.000 por ano. Com o fator R entre 28% e 30%, vira risco: o quanto o DAS subiria se caísse abaixo de 28%. Com menos de 12 meses, receita e folha são anualizadas do mesmo jeito.",
        codigo: "motor/src/oportunidades.rs::fator_r",
    },
    Formula {
        id: "das_separado",
        grupo: "Oportunidades da carteira",
        nome: "DAS com as receitas separadas",
        formula: "separado = Σ receita da classe × efetiva do anexo × (1 − fatias já recolhidas antes); a mais = mínimo(DAS lançado − separado, tributos que saíram)",
        detalhes: "LC 123/2006, art. 18, e Resolução CGSN 140/2018, art. 25. A classe sai dos itens da nota: CSOSN 500 (ou CST 60 e 61) tira o ICMS; CST 04 ou 05 do PIS, e CST 06 nas bebidas frias do varejo, tiram PIS e Cofins; ISS retido tira o ISS; exportação tira PIS, Cofins, IPI e ICMS. Produção própria vai para o Anexo II e serviço para o III, IV ou V. Receita sem nota com itens paga cheio. O que só o NCM sugere fica fora do valor, como a conferir. Até 1% acima da conta separada é arredondamento. PIS e Cofins só saem até o último mês de cobrança deles, antes da CBS; em janeiro e fevereiro de 2027 a fatia deles pode sair no DAS como CBS e IBS, conforme o CGSN decidir, com o mesmo total (a tela avisa). Precisa da validação de um contador.",
        codigo: "motor/src/segregacao.rs::separar",
    },
    Formula {
        id: "oportunidade_despesa",
        grupo: "Oportunidades da carteira",
        nome: "Despesa acima do padrão",
        formula: "padrão = mediana dos 9 meses anteriores; tendência: (média dos 3 últimos − padrão) × 12; pico: valor do mês − padrão",
        detalhes: "Só despesas operacionais, financeiras e outras (custos e impostos andam com a receita; folha fica de fora). Alto = 20% acima do padrão. Dois ou três meses altos = tendência, anualizada (mínimo R$ 2.000 por ano). Um mês só = gasto a conferir, sem anualizar (mínimo R$ 1.000). Exige 6 meses com valor na base.",
        codigo: "motor/src/oportunidades.rs::despesas_acima",
    },
    Formula {
        id: "oportunidade_recebiveis",
        grupo: "Oportunidades da carteira",
        nome: "Caixa a recuperar",
        formula: "Σ títulos a receber com vencimento antes da referência e em aberto nela",
        detalhes: "Referência = fim do mês (ou hoje, se o mês está em curso). Agrupa por devedor e destaca o que tem mais de 90 dias de atraso. Só aparece acima de R$ 500.",
        codigo: "motor/src/oportunidades.rs::recebiveis_vencidos",
    },
    Formula {
        id: "presumido_irpj_csll",
        grupo: "Lucro Presumido (estimativa)",
        nome: "IRPJ e CSLL do trimestre",
        formula: "base = Σ receita da atividade × percentual de presunção + outras receitas; IRPJ = base × 15% + (base − R$ 20.000 × 3) × 10%; CSLL = base × 9%",
        detalhes: "Lei 9.249/1995, arts. 3º, 15 e 20. Percentuais (IRPJ e CSLL): comércio, indústria, transporte de cargas, serviço hospitalar e obra com todo o material, 8% e 12%; transporte de passageiros, 16% e 12%; revenda de combustíveis, 1,6% e 12%; serviços em geral, 32% e 32%. A atividade e a divisão da receita são do escritório. As devoluções de venda abatem a receita. Receitas financeiras, ganhos e outras entram inteiras. Não desconta retenções na fonte. A confirmar por um contador.",
        codigo: "motor/src/presumido.rs::calcular",
    },
    Formula {
        id: "presumido_acima_do_limite",
        grupo: "Lucro Presumido (estimativa)",
        nome: "Presunção maior acima do limite",
        formula: "acima = receita bruta do trimestre − R$ 1.250.000; na parte acima, percentual × 1,10 (2026) ou × 1,20 (2027 em diante); no 4º trimestre, acima = receita do ano − R$ 5.000.000 − o que já contou antes",
        detalhes: "LC 224/2025 e IN RFB 2.305/2025, com a redação da 2.306/2026: 10% no IRPJ desde janeiro de 2026 e na CSLL desde abril, com limite de R$ 3,75 milhões em 2026. LC 239/2026: 20% no IRPJ desde janeiro de 2027 e na CSLL desde março. No 1º trimestre de 2027, o excedente da CSLL se divide pela receita dos meses, porque a lei não diz como. Outras receitas não contam no limite. Se o ano ficar abaixo do que os trimestres contaram, a diferença sai do imposto do 4º trimestre; isso só entra com dezembro e o ano inteiro na base. A regra é discutida no STF.",
        codigo: "motor/src/presumido.rs::acerto_do_ano",
    },
    Formula {
        id: "presumido_pis_cofins_cbs",
        grupo: "Lucro Presumido (estimativa)",
        nome: "PIS/Cofins e CBS do mês",
        formula: "até o último mês de PIS/Cofins: receita bruta do mês × 3,65%; depois: receita × CBS − compras com crédito × CBS, nunca abaixo de zero",
        detalhes: "Usa a mesma data de virada, a mesma alíquota da CBS e a mesma regra de compras com crédito da transição da reforma. Receita de combustíveis fica fora do PIS/Cofins, já recolhidos na refinaria ou na distribuidora, e a CBS de quem os revende não é estimada. Não tira o ICMS da base nem leva sobra de crédito para o mês seguinte.",
        codigo: "motor/src/presumido.rs::calcular",
    },
    Formula {
        id: "comparar_regimes",
        grupo: "Simples ou Lucro Presumido",
        nome: "Simples ou Lucro Presumido",
        formula: "diferença = (IRPJ + CSLL + PIS/Cofins ou CBS + INSS da empresa + ISS + ICMS + IPI do Presumido) − (DAS + o que o Simples paga fora dele)",
        detalhes: "Até 12 meses terminados e com lançamentos, sem projetar os que faltam. O DAS é a conta do Simples, com as receitas separadas quando há notas; os impostos federais do Presumido são a conta do Lucro Presumido. O trimestre que começa antes da janela entra pela diferença. ISS, ICMS, IPI, RAT e terceiros são informados pelo escritório (ISS e ICMS de quem já está no Presumido podem vir dos lançamentos). Faltando um dado, não há vencedor. Diferença menor que 10% do regime mais barato, menos de 6 meses, mais de uma atividade, suposição marcada ou resultado que muda com a CBS deixam a comparação a confirmar.",
        codigo: "motor/src/comparar.rs::painel",
    },
    Formula {
        id: "inss_da_empresa",
        grupo: "Simples ou Lucro Presumido",
        nome: "INSS da empresa sobre a folha",
        formula: "(salários + pró-labore) × 20% + salários × (RAT com FAP + terceiros); na desoneração informada: (salários + pró-labore − 13º) × parte do ano + receita × CPRB antiga × fração do ano + salários × (RAT + terceiros)",
        detalhes: "Lei 8.212/1991, art. 22. Salários e pró-labore vêm das contas de folha, sem FGTS, INSS e encargos, ou da média do mês informada. No Simples já está no DAS, menos no Anexo IV, que paga os 20% e o RAT por fora, sem terceiros. Desoneração da folha (Lei 12.546/2011 com a transição da Lei 14.973/2024), só no Presumido e só quando o escritório informa a alíquota antiga da CPRB: 2025, 5% da folha + 80% da CPRB; 2026, 10% + 60%; 2027, 15% + 40%; 2028 em diante, 20% e sem CPRB. Cada mês segue a regra do seu ano; o 13º lançado não paga a parte da folha na transição. Sem a informação, 20%; o CNAE de setor típico só faz a tela perguntar. A conta mostra quanto os 20% custariam no mesmo ano.",
        codigo: "motor/src/comparar.rs::painel",
    },
    Formula {
        id: "reforma_das_ou_por_fora",
        grupo: "Reforma tributária",
        nome: "IBS/CBS no DAS ou por fora",
        formula: "Por fora = DAS × (1 − fatia CBS+IBS) + (receita − compras com crédito) × (CBS + IBS); crédito dos clientes = vendas a empresas que tomam crédito × (fatia no DAS ou alíquota cheia)",
        detalhes: "LC 214/2025, art. 41, § 3º (opção), art. 47, § 9º (crédito limitado ao pago no DAS) e art. 519 (CBS/IBS no lugar de PIS/Cofins na partilha). Fatia = Cofins + PIS/Pasep da partilha da LC 123/2006; alíquotas são parâmetros. Conferir com especialista tributário.",
        codigo: "motor/src/reforma.rs::simular",
    },
    Formula {
        id: "por_que_mudou",
        grupo: "Rastreio dos números",
        nome: "Causas da variação do resultado",
        formula: "Volume = (vendas₁ − vendas₀) × ticket₀; valor médio = Δvendas − volume; devoluções à parte; custo proporcional = custo₀ × receita₁/receita₀ − custo₀; fora da proporção = Δcusto − proporcional; demais linhas por conta",
        detalhes: "Devolução lançada na conta de receita não conta como venda. Soma das causas = variação do resultado, ao centavo (o arredondamento fica na causa residual). Contas além das 5 maiores entram em \"Outras contas\".",
        codigo: "motor/src/causas.rs::explicar",
    },
    Formula {
        id: "sem_nao_recorrentes",
        grupo: "Rastreio dos números",
        nome: "Resultado sem o que não se repete",
        formula: "Resultado recorrente = resultado do mês − Σ efeito das contas anotadas \"não se repete\"; efeito = conta no mês − conta no mês anterior",
        detalhes: "A anotação é do escritório (memória do escritório). É como se a conta tivesse ficado no nível do mês anterior; o resultado oficial não muda.",
        codigo: "motor/src/causas.rs::sem_nao_recorrentes",
    },
    Formula {
        id: "resultado_por_dia",
        grupo: "Resultado por dia",
        nome: "Resultado por dia, semana e quinzena",
        formula: "Resultado do dia = receita do dia − (custo variável do mês + imposto do mês) × vendas do dia ÷ vendas do mês − custo fixo do mês ÷ dias do mês − fora do padrão do dia",
        detalhes: "Variável = grupo Custos da DRE, menos folha. Imposto = deduções, IRPJ e CSLL. Fixo = as demais despesas que apareceram em todos os 3 meses anteriores. Fora do padrão = conta que não é de todo mês, ou o que passou do habitual (mediana) em mais de 20% e pelo menos R$ 1.000: entra inteiro no dia em que chegou. O arredondamento é feito no acumulado, então a soma dos dias é o total do mês ao centavo. No mês completo, o acumulado final é o resultado da DRE.",
        codigo: "motor/src/diario.rs::repartir",
    },
    Formula {
        id: "projecao_do_mes",
        grupo: "Resultado por dia",
        nome: "Projeção do fim do mês",
        formula: "Receita = vendas até hoje + média do que entrou depois deste dia nos 3 meses anteriores × ritmo; ritmo = 1 + (vendas até hoje ÷ média até este dia − 1) × nº de vendas ÷ (nº de vendas + 100); custo variável e imposto = taxa dos 3 meses × vendas do mês; custo fixo = previsto até chegar, depois o real",
        detalhes: "A comparação de vendas fica entre 0,5 e 2, e pesa pouco quando há poucas vendas, porque aí a diferença pode ser acaso. Previsto = mediana dos 3 meses anteriores. Custo variável já lançado acima da taxa prevalece. Precisa de 2 meses anteriores com lançamentos. Gasto que não é de todo mês não é previsto: só entra quando chega.",
        codigo: "motor/src/diario.rs::estimar",
    },
    Formula {
        id: "faixa_da_projecao",
        grupo: "Resultado por dia",
        nome: "Faixa da projeção",
        formula: "Faixa = projeção + menor erro (até zero) a projeção + maior erro (a partir de zero); erro = resultado real − resultado projetado no mesmo dia, em até 6 meses anteriores",
        detalhes: "Cada teste usa só lançamentos com competência até aquele dia e os meses de antes. Com menos de 3 meses testados não há faixa. Lançamento que chegou atrasado conta como conhecido na data de competência, então o erro real pode ser maior.",
        codigo: "motor/src/diario.rs::medir_erro",
    },
    Formula {
        id: "dia_que_se_paga",
        grupo: "Resultado por dia",
        nome: "Dia em que o mês se paga",
        formula: "Primeiro dia em que Σ (receita − custo variável − imposto) ≥ custo fixo do mês + fora do padrão; falta vender = o que falta cobrir ÷ (sobra ÷ vendas)",
        detalhes: "Usa o custo fixo do mês inteiro, não a parte de cada dia. Sobra = vendas menos custo variável e imposto. Sem sobra, vender mais não paga o mês.",
        codigo: "motor/src/diario.rs::equilibrio",
    },
    Formula {
        id: "caixa_13_semanas",
        grupo: "Caixa",
        nome: "Caixa das próximas 13 semanas",
        formula: "Saldo da semana = saldo anterior + entradas − saídas; a receber = vencimento + atraso típico do cliente; mensal = mediana dos 3 últimos períodos no dia típico; frequente = total de 90 dias ÷ 90 × 7 por semana, a partir do prazo típico",
        detalhes: "Saldo de partida = saldo inicial + extrato até a data base. Recebível vencido há mais de 30 dias fica fora (duvidoso). Conta mensal com título lançado a até 10 dias da data típica não entra de novo. Falta = −(menor saldo), se negativo.",
        codigo: "motor/src/caixa.rs::prever",
    },
    Formula {
        id: "benchmark_cnae",
        grupo: "Comparação",
        nome: "Comparação com empresas do mesmo CNAE",
        formula: "Indicador = Σ conta em 12 meses ÷ Σ receita bruta em 12 meses; mediana e quartis do grupo por interpolação linear; ganho na mediana = (indicador − mediana) × receita média mensal",
        detalhes: "Grupo = nível de CNAE mais específico (subclasse → classe → grupo → divisão) com pelo menos 5 outras empresas com 6 meses ou mais. Empresas de fora da carteira entram só se forem 5 ou mais. Nenhuma empresa é identificada. É comparação, não meta.",
        codigo: "motor/src/benchmark.rs::comparar",
    },
];

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ids_unicos() {
        let mut ids: Vec<&str> = FORMULAS.iter().map(|f| f.id).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }

    #[test]
    fn codigo_aponta_para_funcoes_existentes() {
        let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for f in FORMULAS {
            let (arquivo, funcao) = f.codigo.split_once("::").expect("formato arquivo::função");
            let fonte = std::fs::read_to_string(raiz.join(arquivo)).unwrap_or_else(|_| panic!("{arquivo} não existe"));
            assert!(fonte.contains(&format!("fn {funcao}(")), "{}: função {funcao} não está em {arquivo}", f.id);
        }
    }
}
