//! Pacote de revisão do contador (X1): as abas que completam o Excel do fechamento
//! (Como ler, Impostos, Conciliação, Ajustes, Pendências, Checklist e Obrigações).
//!
//! Nenhuma regra fiscal é feita aqui. O DAS é o de `simples::Base::estimar` (o motor); a
//! planilha só mostra a mesma conta em fórmulas, com o valor do motor gravado junto. Os
//! totais e as ligações entre as abas também vão como fórmula.

use std::collections::HashMap;

use chrono::NaiveDateTime;
use rust_xlsxwriter::utility::row_col_to_cell;

use super::*;
use crate::util::somar_meses;

/// Uma conta do Simples já feita pelo motor, com os meses do RBT12 para a planilha.
pub struct Das {
    pub est: crate::simples::EstimativaDas,
    /// (mês, vendas, devoluções) da janela do RBT12, em centavos.
    pub meses: Vec<(String, i64, i64)>,
    pub vendas_mes: i64,
    pub devolucoes_mes: i64,
}

/// Um movimento do extrato do mês e o que o explica.
pub struct Movimento {
    pub data: String,
    pub conta: Option<String>,
    pub descricao: Option<String>,
    /// Entrada positiva, saída negativa.
    pub centavos: i64,
    /// (descrição, valor com o mesmo sinal) do lançamento ligado.
    pub lancado: Option<(String, i64)>,
    /// conciliado | sem lançamento | transferência
    pub situacao: &'static str,
    pub explicacao: String,
}

/// Ajuste aprovado (valendo ou desfeito) ou ainda a decidir.
pub struct LinhaAjuste {
    pub data: String,
    pub tipo: String,
    pub descricao: String,
    pub aprovado: String,
    /// valendo | desfeito | a decidir
    pub situacao: &'static str,
    pub centavos: i64,
}

pub struct Pacote {
    /// `Err` diz por que o pacote não traz a conta do imposto.
    pub das: Result<Das, String>,
    pub movimentos: Vec<Movimento>,
    pub ajustes: Vec<LinhaAjuste>,
    pub pendencias: Vec<crate::aprovacao::Pendencia>,
    pub checklist: Vec<crate::checklist::Item>,
    /// Mês de vencimento das guias (o seguinte ao fechamento).
    pub mes_guias: String,
    pub guias: Vec<crate::obrigacoes::Linha>,
    pub revisao: Option<crate::revisao::Resumo>,
}

fn sinal(tipo: &str, centavos: i64) -> i64 {
    if matches!(tipo, "credito" | "receita") { centavos } else { -centavos }
}

fn especie(e: &str) -> &'static str {
    match e {
        "lancar_movimento" => "Lançar movimento do extrato",
        "conciliar" => "Ligar extrato ao lançamento",
        "definir_conta" => "Pôr a conta bancária",
        "provisionar" => "Provisão",
        "estornar_provisao" => "Estorno de provisão",
        _ => "Ajuste",
    }
}

fn dia(d: &str) -> String {
    match (d.get(0..4), d.get(5..7), d.get(8..10)) {
        (Some(a), Some(m), Some(x)) => format!("{x}/{m}/{a}"),
        _ => d.into(),
    }
}

/// aprovado_em, espécie, descrição, centavos, aprovado_por, desfeito_por, desfeito_em
type LinhaAplicado = (String, String, String, i64, String, Option<String>, Option<String>);
type LinhaMov = (i64, String, String, f64, Option<String>, Option<String>, Option<String>, Option<String>, Option<f64>);

/// Lê o que as abas novas mostram. Só lê (o checklist do mês é criado se ainda não existe).
pub async fn carregar(pool: &SqlitePool, cliente_id: i64, competencia: &str, agora: NaiveDateTime) -> anyhow::Result<Pacote> {
    let (ini, fim) = intervalo_mes(competencia).ok_or_else(|| anyhow::anyhow!("competência inválida; use AAAA-MM"))?;
    let hoje = agora.date();
    let (regime, escritorio): (Option<String>, i64) = sqlx::query_as("SELECT regime_tributario, escritorio_id FROM clientes WHERE id = ?").bind(cliente_id).fetch_one(pool).await?;
    let das = if regime.as_deref().is_some_and(|r| r != "simples_nacional") {
        Err(format!("O regime cadastrado é \"{}\": o pacote traz a conta do DAS só para o Simples Nacional.", regime.unwrap_or_default()))
    } else {
        match crate::simples::Base::ler(pool, cliente_id, competencia, competencia).await {
            Ok(b) => match b.estimar(competencia, None) {
                Ok(est) => {
                    let (vendas_mes, devolucoes_mes) = b.vendas_do_mes(competencia);
                    Ok(Das { meses: b.meses_do_rbt12(competencia), vendas_mes, devolucoes_mes, est })
                }
                Err(e) => Err(e.to_string()),
            },
            Err(crate::simples::ErroSimples::Banco(e)) => return Err(e.into()),
            Err(e) => Err(e.to_string()),
        }
    };

    // o agente: o que ele propõe para cada movimento e o que ainda está para decidir
    let painel = crate::ajustes::painel(pool, cliente_id, competencia, hoje).await?;
    let mut por_movimento: HashMap<i64, String> = HashMap::new();
    for it in &painel.itens {
        if let crate::ajustes::Ajuste::LancarMovimento { movimento_id, .. } | crate::ajustes::Ajuste::Conciliar { movimento_id, .. } = &it.candidato.ajuste {
            let estado = match it.proposta.as_ref().map(|p| p.estado.as_str()) {
                Some("pendente") => " Proposta aguardando aprovação.",
                Some("recusada") => " Proposta recusada pelo escritório.",
                _ => "",
            };
            let cliente = it.resposta_cliente.as_deref().map(|r| format!(" O cliente respondeu: \"{r}\".")).unwrap_or_default();
            por_movimento.insert(*movimento_id, format!("O agente propõe: {}. {}{estado}{cliente}", it.candidato.descricao, it.candidato.motivo));
        }
    }
    let linhas: Vec<LinhaMov> = sqlx::query_as(
        "SELECT m.id, m.data, m.tipo, m.valor, m.descricao, cb.nome, l.tipo, l.descricao, COALESCE(l.valor_pago, l.valor)
         FROM movimentos_bancarios m LEFT JOIN contas_bancarias cb ON cb.id = m.conta_bancaria_id LEFT JOIN lancamentos l ON l.id = m.lancamento_id
         WHERE m.cliente_id = ? AND m.origem = 'banco' AND m.data >= ? AND m.data < ? ORDER BY m.data, m.id",
    )
    .bind(cliente_id)
    .bind(&ini)
    .bind(&fim)
    .fetch_all(pool)
    .await?;
    let soltos: Vec<(i64, String, String, i64, String)> = linhas
        .iter()
        .filter(|l| l.8.is_none())
        .map(|l| (l.0, l.1.get(0..10).unwrap_or(&l.1).to_string(), l.2.clone(), (l.3 * 100.0).round() as i64, l.5.clone().unwrap_or_default()))
        .collect();
    let (transferencias, _) = crate::ajustes::transferencias(&soltos);
    let movimentos = linhas
        .into_iter()
        .map(|(id, data, tipo, valor, descricao, conta, tipo_l, descr_l, valor_l)| {
            let centavos = sinal(&tipo, (valor * 100.0).round() as i64);
            let lancado = valor_l.map(|v| (descr_l.unwrap_or_else(|| "lançamento sem descrição".into()), sinal(tipo_l.as_deref().unwrap_or("despesa"), (v * 100.0).round() as i64)));
            let (situacao, explicacao) = match &lancado {
                Some((d, c)) if *c == centavos => ("conciliado", format!("Ligado ao lançamento \"{d}\".")),
                Some((d, c)) => ("conciliado", format!("Ligado a \"{d}\", pago com {} de diferença: juros, multa ou desconto.", formatar_reais((centavos - c) as f64 / 100.0))),
                None if transferencias.contains(&id) => ("transferência", "Transferência entre contas da empresa: não é receita nem despesa.".into()),
                None => ("sem lançamento", por_movimento.get(&id).cloned().unwrap_or_else(|| "Sem lançamento e sem proposta do agente: pergunte ao cliente o que é.".into())),
            };
            Movimento { data, conta, descricao, centavos, lancado, situacao, explicacao }
        })
        .collect();

    let aplicados: Vec<LinhaAplicado> = sqlx::query_as(
        "SELECT aprovado_em, especie, descricao, centavos, aprovado_por, desfeito_por, desfeito_em
         FROM ajustes_contabeis WHERE cliente_id = ? AND competencia = ? ORDER BY aprovado_em, id",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    let mut ajustes: Vec<LinhaAjuste> = aplicados
        .into_iter()
        .map(|(em, esp, descricao, centavos, por, desf_por, desf_em)| {
            let desfeito = desf_em.is_some();
            LinhaAjuste {
                data: dia(&em),
                tipo: especie(&esp).into(),
                descricao,
                aprovado: if desfeito {
                    format!("{por} em {}; desfeito por {} em {}", data_hora(&em), desf_por.unwrap_or_default(), data_hora(&desf_em.unwrap_or_default()))
                } else {
                    format!("{por} em {}", data_hora(&em))
                },
                situacao: if desfeito { "desfeito" } else { "valendo" },
                centavos,
            }
        })
        .collect();
    // o mesmo critério do painel de ajustes: recusado não entra no "a decidir"
    for it in painel.itens.iter().filter(|i| i.proposta.as_ref().is_none_or(|p| p.estado != "recusada")) {
        let c = &it.candidato;
        let espera = if it.proposta.as_ref().is_some_and(|p| p.estado == "pendente") { "proposto, aguardando aprovação" } else { "ainda não proposto" };
        ajustes.push(LinhaAjuste {
            data: dia(&c.data),
            tipo: especie(c.especie).into(),
            descricao: format!("{}. {}", c.descricao, c.motivo),
            aprovado: espera.into(),
            situacao: "a decidir",
            centavos: c.efeito,
        });
    }

    let pendencias = crate::aprovacao::pendencias(pool, cliente_id, competencia, agora).await?.itens;
    let checklist = crate::checklist::obter(pool, cliente_id, competencia, agora).await?.itens;
    let revisao = Some(crate::revisao::resumo(pool, cliente_id, competencia, agora).await?);
    let mes_guias = somar_meses(competencia, 1).unwrap_or_default();
    let guias = crate::obrigacoes::painel(pool, escritorio, &[cliente_id], &mes_guias, hoje, "").await?.linhas;
    Ok(Pacote { das, movimentos, ajustes, pendencias, checklist, mes_guias, guias, revisao })
}

/// Onde achar no Excel o que a tela aponta com um link.
pub(super) fn aba_do_link(link: &str) -> &'static str {
    match link {
        "/ajustes" => "Ajustes",
        "/checklist" | "/papeis" => "Checklist",
        "/notas" => "Impostos",
        "/plano-contas" => "DRE",
        "/fontes" | "/saude-dados" => "Lançamentos",
        _ => "Pendências",
    }
}

/// As abas do pacote e o que conferir em cada uma (o mesmo texto vai para o PDF).
pub const ABAS_GUIA: [(&str, &str); 10] = [
    ("Resumo", "Os números do mês e o texto do fechamento. Confira se o resultado e o caixa fazem sentido para a empresa."),
    ("DRE", "Cada linha da DRE do mês e do mês anterior. O resultado é a soma das linhas que somam menos as que subtraem; olhe as variações grandes."),
    ("Impostos", "O DAS do mês com a conta inteira: os 12 meses do RBT12, a faixa, a alíquota nominal, a parcela a deduzir e a alíquota efetiva. Compare com o PGDAS-D."),
    ("Conciliação", "Cada movimento do extrato e o lançamento ligado a ele. A diferença do mês é explicada linha a linha; a sobra sem explicação deve ser zero."),
    ("Ajustes", "O que o agente propôs e o escritório aprovou, com o efeito no resultado, e o que ainda está para decidir."),
    ("Pendências", "O que ainda falta para aprovar o mês, com o valor e onde resolver."),
    ("Checklist", "O que foi conferido no mês, por quem e quando. As conferências automáticas a Ledvia conclui sozinha."),
    ("Obrigações", "As guias que vencem no mês seguinte: situação, quem é o responsável e se o cliente abriu."),
    ("O que mudou", "As causas da variação do resultado em relação ao mês anterior, com a conta de cada uma."),
    ("Lançamentos", "Todos os lançamentos do mês, na mesma base da DRE. O total confere com a DRE na última linha."),
];

/// Um ponto de atenção do mês: o texto, o valor (se há) e onde achar no Excel.
pub struct Ponto {
    pub tipo: &'static str,
    pub texto: String,
    pub centavos: i64,
    pub onde: String,
}

/// Endereço de outra aba, sempre entre aspas: `'Impostos'!B30`.
fn em(aba: &str, l: u32, c: u16) -> String {
    format!("'{aba}'!{}", row_col_to_cell(l, c))
}

/// Uma célula de outra aba com o valor que ela tem: a aba Como ler puxa por fórmula.
#[derive(Clone)]
pub(super) struct Ref {
    pub endereco: String,
    pub valor: f64,
}

#[derive(Default)]
pub(super) struct Refs {
    pub das: Option<Ref>,
    pub conc_total: Option<Ref>,
    pub conc_sem: Option<Ref>,
    pub conc_sobra: Option<Ref>,
    pub aj_valendo: Option<Ref>,
    pub aj_decidir: Option<Ref>,
    pub pend_qtd: Option<Ref>,
    pub check_feitos: Option<Ref>,
    pub check_total: Option<Ref>,
    pub guias_a_gerar: Option<Ref>,
}

/// Linha do fim de uma tabela com o rótulo na coluna `cr` e a fórmula em `cv`.
/// `cols` = (última coluna, coluna do rótulo, coluna do valor); `linha` = (rótulo, fórmula, valor).
fn rodape(a: &mut Worksheet, e: &Estilos, l: u32, cols: (u16, u16, u16), linha: (&str, &str, f64), f: &Format) -> Feito {
    let ((ultima, cr, cv), (rotulo, conta, valor)) = (cols, linha);
    for c in 0..=ultima {
        a.write_blank(l, c, &e.texto)?;
    }
    texto(a, l, cr, rotulo, &e.texto)?;
    formula(a, l, cv, conta, valor, f)
}

impl Relatorio {
    /// Linha (0-based) de um grupo na aba DRE.
    fn linha_dre(&self, grupo: &str) -> Option<u32> {
        self.metricas.dre.iter().position(|d| d.grupo == grupo).map(|i| 5 + i as u32)
    }

    pub(super) fn aba_impostos(&self, a: &mut Worksheet, e: &Estilos, p: &Pacote) -> Result<Option<Ref>, XlsxError> {
        const ABA: &str = "Impostos";
        self.cabecalho(a, e, ABA, 3)?;
        for (c, w) in [34, 22, 20, 70].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        let d = match &p.das {
            Ok(d) => d,
            Err(motivo) => {
                paragrafo(a, 4, 3, 140, motivo, &e.aviso)?;
                return Ok(None);
            }
        };
        let x = &d.est;
        let anexo = if x.anexo_aplicado != x.anexo_configurado {
            format!("Anexo {} (cadastro no Anexo {}, mudou pelo fator R)", x.anexo_aplicado, x.anexo_configurado)
        } else {
            format!("Anexo {}", x.anexo_aplicado)
        };
        paragrafo(
            a,
            3,
            3,
            140,
            &format!("Simples Nacional, {anexo}. DAS estimado pelo motor da Ledvia com as tabelas da LC 123/2006; cada número abaixo é uma fórmula. Confira o valor oficial no PGDAS-D."),
            &e.paragrafo,
        )?;
        a.write_string_with_format(5, 0, "Mês do RBT12", &e.cab)?;
        a.write_string_with_format(5, 1, "Receita bruta", &e.cab_num)?;
        a.write_string_with_format(5, 2, "Devoluções", &e.cab_num)?;
        a.write_string_with_format(5, 3, "Como entra", &e.cab_recuo)?;
        let mut l = 6u32;
        for (m, v, dv) in &d.meses {
            texto(a, l, 0, &mes_longo(m), &e.texto)?;
            a.write_number_with_format(l, 1, *v as f64 / 100.0, &e.dinheiro)?;
            a.write_number_with_format(l, 2, *dv as f64 / 100.0, &e.dinheiro)?;
            texto(a, l, 3, if *v == 0 { "mês sem receita: entra como zero" } else { "receita bruta da DRE daquele mês" }, &e.recuo)?;
            l += 1;
        }
        let (v12, d12): (i64, i64) = (d.meses.iter().map(|m| m.1).sum(), d.meses.iter().map(|m| m.2).sum());
        let tot = l;
        texto(a, tot, 0, "Soma da janela", &e.total)?;
        formula(a, tot, 1, &format!("=ROUND(SUM(B7:B{tot}),2)"), v12 as f64 / 100.0, &e.total_dinheiro)?;
        formula(a, tot, 2, &format!("=ROUND(SUM(C7:C{tot}),2)"), d12 as f64 / 100.0, &e.total_dinheiro)?;
        a.write_blank(tot, 3, &e.total)?;
        let t1 = tot + 1;
        // a conta, de cima para baixo; as linhas são fixas a partir daqui
        let c0 = tot + 2;
        a.write_string_with_format(c0, 0, "A conta do DAS", &e.cab)?;
        a.write_string_with_format(c0, 1, mes_curto(&x.competencia), &e.cab_num)?;
        a.write_blank(c0, 2, &e.cab)?;
        a.write_string_with_format(c0, 3, "Como sai", &e.cab_recuo)?;
        let r = |k: u32| c0 + 1 + k; // linha 0-based do passo k
        let b = |k: u32| format!("B{}", r(k) + 1);
        let (n, rbt, faixa, nom, parc, ef, vendas, dev, saldo, base, das) = (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
        let tab0 = r(das) + 3; // primeira linha da tabela do anexo
        let (lim, noms, parcs) = (format!("$B${}:$B${}", tab0 + 1, tab0 + 6), format!("$C${}:$C${}", tab0 + 1, tab0 + 6), format!("$D${}:$D${}", tab0 + 1, tab0 + 6));
        let pct2 = e.dinheiro.clone().set_num_format("0.00%");
        let pct4 = e.dinheiro.clone().set_num_format("0.0000%");
        let inteiro = e.dinheiro.clone().set_num_format("0");
        let meses_base = x.meses_base;
        let (conta_rbt, nota_rbt) = match meses_base {
            12 => (format!("=MAX(ROUND(B{t1}-C{t1},2),0)"), "Soma dos 12 meses (vendas menos devoluções)".to_string()),
            1..=11 => (format!("=MAX(B{t1}-C{t1},0)/{}*12", b(n)), format!("Início de atividade: média dos {meses_base} meses × 12 (LC 123, art. 18, § 2º)")),
            _ if x.rbt12 > 0.0 => (format!("={}*12", b(base)), "Primeiro mês de atividade: receita do mês × 12".to_string()),
            _ => ("=0".to_string(), "Primeiro ou segundo mês de atividade (regra de 2027): 1ª faixa".to_string()),
        };
        let vendas_dre = self.linha_dre("receita_bruta").filter(|_| self.metricas.dre.iter().any(|g| g.grupo == "receita_bruta" && (g.valor * 100.0).round() as i64 == d.vendas_mes));
        let dinheiro = &e.dinheiro;
        a.write_number_with_format(r(n), 1, meses_base as f64, &inteiro)?;
        texto(a, r(n), 0, "Meses na conta do RBT12", &e.texto)?;
        texto(a, r(n), 3, "12 = empresa com mais de um ano; menos = início de atividade", &e.recuo)?;
        let passos: [(u32, &str, String, f64, &Format, String); 10] = [
            (rbt, "RBT12 (receita de 12 meses)", conta_rbt, x.rbt12, dinheiro, nota_rbt),
            (
                faixa,
                "Faixa",
                format!("=MIN(COUNTIF({lim},\"<\"&{})+1,6)", b(rbt)),
                x.faixa as f64,
                &inteiro,
                "A primeira faixa cujo limite cobre o RBT12 (tabela abaixo); acima de R$ 4,8 milhões, com o ano dentro do limite, a última (Res. CGSN 140/2018, art. 22, § 5º)".into(),
            ),
            (nom, "Alíquota nominal", format!("=INDEX({noms},{})", b(faixa)), x.aliquota_nominal, &pct2, "Da tabela do anexo, na faixa".into()),
            (parc, "Parcela a deduzir", format!("=INDEX({parcs},{})", b(faixa)), x.parcela_deduzir, dinheiro, "Da tabela do anexo, na faixa".into()),
            (
                ef,
                "Alíquota efetiva",
                format!("=IF({0}<=0,{1},({0}*{1}-{2})/{0})", b(rbt), b(nom), b(parc)),
                x.aliquota_cheia(),
                &pct4,
                "(RBT12 × nominal − parcela a deduzir) ÷ RBT12".into(),
            ),
            (
                vendas,
                "Vendas do mês",
                vendas_dre.map(|l| format!("='DRE'!C{}", l + 1)).unwrap_or_default(),
                d.vendas_mes as f64 / 100.0,
                dinheiro,
                if vendas_dre.is_some() { "Receita bruta da aba DRE".into() } else { "Receita bruta do mês na base do imposto".into() },
            ),
            (dev, "Devoluções de venda do mês", String::new(), d.devolucoes_mes as f64 / 100.0, dinheiro, "Abatem a receita do mês (Res. CGSN 140/2018, art. 17)".into()),
            (
                saldo,
                "Saldo de devolução de meses anteriores",
                String::new(),
                x.saldo_devolucao_anterior,
                dinheiro,
                "Devolução que passou das vendas em meses anteriores e ainda não foi abatida (Res. CGSN 140/2018, art. 17, II)".into(),
            ),
            (base, "Receita do mês (base do DAS)", format!("=MAX(ROUND({}-{}-{},2),0)", b(vendas), b(dev), b(saldo)), x.receita_mes, dinheiro, "Vendas menos devoluções menos o saldo de meses anteriores".into()),
            (das, "DAS estimado", format!("=ROUND({}*{},2)", b(base), b(ef)), x.das_estimado, &e.total_dinheiro, "Receita do mês × alíquota efetiva, arredondado ao centavo".into()),
        ];
        let total_recuo = e.total.clone().set_align(FormatAlign::Left).set_indent(1);
        for (k, rotulo, conta, valor, f, nota) in &passos {
            let destaque = *k == das;
            texto(a, r(*k), 0, rotulo, if destaque { &e.total } else { &e.texto })?;
            if conta.is_empty() {
                a.write_number_with_format(r(*k), 1, *valor, f)?;
            } else {
                formula(a, r(*k), 1, conta, *valor, f)?;
            }
            a.write_blank(r(*k), 2, if destaque { &e.total } else { &e.texto })?;
            texto(a, r(*k), 3, nota, if destaque { &total_recuo } else { &e.recuo })?;
        }
        // a tabela do anexo aplicado: é dela que a faixa, a nominal e a parcela saem
        let th = tab0 - 1;
        for (c, t) in [format!("Faixa do Anexo {}", x.anexo_aplicado), "Receita de 12 meses até".into(), "Alíquota nominal".into(), "Parcela a deduzir".into()].iter().enumerate() {
            a.write_string_with_format(th, c as u16, t, if c == 0 { &e.cab } else { &e.cab_num })?;
        }
        if let Some(t) = crate::simples::tabela(&x.anexo_aplicado) {
            for (i, (limite, nominal, parcela)) in t.iter().enumerate() {
                let l = tab0 + i as u32;
                let f = if i + 1 == x.faixa { e.total.clone() } else { e.texto.clone() };
                a.write_string_with_format(l, 0, format!("{}ª faixa{}", i + 1, if i + 1 == x.faixa { " (a do mês)" } else { "" }), &f)?;
                a.write_number_with_format(l, 1, *limite, dinheiro)?;
                a.write_number_with_format(l, 2, *nominal, &pct2)?;
                a.write_number_with_format(l, 3, *parcela, dinheiro)?;
            }
        }
        let mut l = tab0 + 7;
        if let Some(f) = &x.fator_r {
            paragrafo(
                a,
                l,
                3,
                140,
                &format!(
                    "Fator R: folha de 12 meses de {} ÷ receita = {} (28% ou mais leva ao Anexo III). Anexo aplicado: {}.",
                    formatar_reais(f.folha_12m),
                    motor::simples::pct(f.razao, 2),
                    x.anexo_aplicado
                ),
                &e.paragrafo,
            )?;
            l += 2;
        }
        a.write_string_with_format(l, 0, "A conta em palavras (do motor)", &e.secao)?;
        l += 1;
        for t in &x.passos {
            paragrafo(a, l, 3, 140, t, &e.paragrafo)?;
            l += 1;
        }
        if !x.avisos.is_empty() {
            l += 1;
            a.write_string_with_format(l, 0, "Avisos", &e.secao)?;
            l += 1;
            for t in &x.avisos {
                paragrafo(a, l, 3, 140, t, &e.aviso)?;
                l += 1;
            }
        }
        a.set_freeze_panes(6, 0)?;
        Ok(Some(Ref { endereco: em(ABA, r(das), 1), valor: x.das_estimado }))
    }

    pub(super) fn aba_conciliacao(&self, a: &mut Worksheet, e: &Estilos, p: &Pacote, refs: &mut Refs) -> Feito {
        const ABA: &str = "Conciliação";
        self.cabecalho(a, e, ABA, 7)?;
        for (c, w) in [12, 20, 40, 16, 16, 16, 16, 64].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        a.set_landscape();
        paragrafo(a, 3, 7, 190, "Extrato do banco contra os lançamentos do sistema. Diferença = valor no extrato menos o lançado; cada diferença tem a explicação ao lado.", &e.paragrafo)?;
        for (c, t) in ["Data", "Conta", "Descrição no extrato", "No extrato", "Lançado", "Diferença", "Situação", "Explicação"].into_iter().enumerate() {
            a.write_string_with_format(4, c as u16, t, if (3..=5).contains(&c) { &e.cab_num } else if c == 7 { &e.cab_recuo } else { &e.cab })?;
        }
        let mut l = 5u32;
        if p.movimentos.is_empty() {
            texto(a, l, 0, "Sem extrato bancário no mês: a conciliação não foi feita.", &e.sub)?;
            l += 1;
        }
        for m in &p.movimentos {
            let partes: Vec<u16> = m.data.get(0..10).unwrap_or("").split('-').filter_map(|x| x.parse().ok()).collect();
            match partes.as_slice() {
                [ano, mes, d] if ExcelDateTime::from_ymd(*ano, *mes as u8, *d as u8).is_ok() => {
                    a.write_datetime_with_format(l, 0, ExcelDateTime::from_ymd(*ano, *mes as u8, *d as u8)?, &e.data)?;
                }
                _ => texto(a, l, 0, &m.data, &e.texto)?,
            }
            texto(a, l, 1, m.conta.as_deref().unwrap_or("—"), &e.texto)?;
            texto(a, l, 2, m.descricao.as_deref().unwrap_or("—"), &e.texto)?;
            a.write_number_with_format(l, 3, m.centavos as f64 / 100.0, &e.dinheiro)?;
            match &m.lancado {
                Some((_, c)) => {
                    a.write_number_with_format(l, 4, *c as f64 / 100.0, &e.dinheiro)?;
                }
                None => {
                    a.write_blank(l, 4, &e.dinheiro)?;
                }
            }
            let dif = (m.centavos - m.lancado.as_ref().map_or(0, |x| x.1)) as f64 / 100.0;
            formula(a, l, 5, &format!("=ROUND(D{0}-E{0},2)", l + 1), dif, &e.dinheiro)?;
            texto(a, l, 6, m.situacao, &e.suave)?;
            texto(a, l, 7, &m.explicacao, &e.recuo)?;
            l += 1;
        }
        let ult = l; // última linha de dados, contada a partir de 1
        let soma = |f: &dyn Fn(&Movimento) -> i64| p.movimentos.iter().map(f).sum::<i64>() as f64 / 100.0;
        let total = soma(&|m| m.centavos - m.lancado.as_ref().map_or(0, |x| x.1));
        let por = |s: &str| soma(&|m| if m.situacao == s { m.centavos - m.lancado.as_ref().map_or(0, |x| x.1) } else { 0 });
        texto(a, l, 0, "Total", &e.total)?;
        for c in [1, 2, 6, 7] {
            a.write_blank(l, c, &e.total)?;
        }
        formula(a, l, 3, &format!("=ROUND(SUM(D6:D{ult}),2)"), soma(&|m| m.centavos), &e.total_dinheiro)?;
        formula(a, l, 4, &format!("=ROUND(SUM(E6:E{ult}),2)"), soma(&|m| m.lancado.as_ref().map_or(0, |x| x.1)), &e.total_dinheiro)?;
        formula(a, l, 5, &format!("=ROUND(SUM(F6:F{ult}),2)"), total, &e.total_dinheiro)?;
        let t = l + 1;
        refs.conc_total = Some(Ref { endereco: em(ABA, l, 5), valor: arred2(total) });
        let sumif = |s: &str| format!("=ROUND(SUMIF(G6:G{ult},\"{s}\",F6:F{ult}),2)");
        let linhas = [
            ("Sem lançamento no sistema (o agente propõe ou o cliente explica)", sumif("sem lançamento"), arred2(por("sem lançamento"))),
            ("Transferências entre contas da empresa", sumif("transferência"), arred2(por("transferência"))),
            ("Diferença de valor nos conciliados (juros, multa, desconto)", sumif("conciliado"), arred2(por("conciliado"))),
            ("Diferença sem explicação (deve ser zero)", format!("=ROUND(F{t}-F{}-F{}-F{},2)", t + 1, t + 2, t + 3), 0.0),
        ];
        for (i, (rotulo, conta, valor)) in linhas.iter().enumerate() {
            let k = l + 1 + i as u32;
            rodape(a, e, k, (7, 2, 5), (rotulo, conta, *valor), &e.dinheiro)?;
        }
        refs.conc_sem = Some(Ref { endereco: em(ABA, l + 1, 5), valor: linhas[0].2 });
        refs.conc_sobra = Some(Ref { endereco: em(ABA, l + 4, 5), valor: 0.0 });
        let n_sem = p.movimentos.iter().filter(|m| m.situacao == "sem lançamento").count();
        rodape(a, e, l + 5, (7, 2, 5), ("Movimentos sem lançamento", &format!("=COUNTIF(G6:G{ult},\"sem lançamento\")"), n_sem as f64), &e.dinheiro.clone().set_num_format("0"))?;
        if !p.movimentos.is_empty() {
            a.autofilter(4, 0, ult - 1, 7)?;
        }
        a.set_freeze_panes(5, 0)?;
        Ok(())
    }

    pub(super) fn aba_ajustes(&self, a: &mut Worksheet, e: &Estilos, p: &Pacote, linha_resultado: u32, refs: &mut Refs) -> Feito {
        const ABA: &str = "Ajustes";
        self.cabecalho(a, e, ABA, 5)?;
        for (c, w) in [12, 26, 70, 40, 18, 18].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        a.set_landscape();
        paragrafo(a, 3, 5, 180, "Ajustes que o agente da Ledvia propôs. Os aprovados já estão nos lançamentos e na DRE; os \"a decidir\" ainda não mudaram nada.", &e.paragrafo)?;
        for (c, t) in ["Data", "Tipo", "O que faz", "Aprovação", "Situação", "Efeito no resultado"].into_iter().enumerate() {
            a.write_string_with_format(4, c as u16, t, if c == 5 { &e.cab_num } else { &e.cab })?;
        }
        let mut l = 5u32;
        if p.ajustes.is_empty() {
            texto(a, l, 0, "Nenhum ajuste no mês.", &e.sub)?;
            l += 1;
        }
        for x in &p.ajustes {
            texto(a, l, 0, &x.data, &e.texto)?;
            texto(a, l, 1, &x.tipo, &e.texto)?;
            texto(a, l, 2, &x.descricao, &e.texto)?;
            texto(a, l, 3, &x.aprovado, &e.suave)?;
            texto(a, l, 4, x.situacao, &e.suave)?;
            a.write_number_with_format(l, 5, x.centavos as f64 / 100.0, &e.dinheiro)?;
            l += 1;
        }
        let ult = l;
        let por = |s: &str| arred2(p.ajustes.iter().filter(|x| x.situacao == s).map(|x| x.centavos).sum::<i64>() as f64 / 100.0);
        let valendo = por("valendo");
        let decidir = por("a decidir");
        let sumif = |s: &str| format!("=ROUND(SUMIF(E6:E{ult},\"{s}\",F6:F{ult}),2)");
        let k = l + 1;
        let linhas = [
            ("Efeito dos ajustes aprovados (valendo)", sumif("valendo"), valendo),
            ("Resultado na DRE (já com os aprovados)", format!("='DRE'!C{linha_resultado}"), self.metricas.resultado),
            ("Resultado sem os ajustes aprovados", format!("=ROUND(F{}-F{},2)", k + 1, k), arred2(self.metricas.resultado - valendo)),
            ("Efeito se aprovar os que estão a decidir", sumif("a decidir"), decidir),
        ];
        for (i, (rotulo, conta, valor)) in linhas.iter().enumerate() {
            rodape(a, e, l + i as u32, (5, 2, 5), (rotulo, conta, *valor), &e.dinheiro)?;
        }
        refs.aj_valendo = Some(Ref { endereco: em(ABA, l, 5), valor: valendo });
        refs.aj_decidir = Some(Ref { endereco: em(ABA, l + 3, 5), valor: decidir });
        a.set_freeze_panes(5, 0)?;
        Ok(())
    }

    pub(super) fn aba_pendencias(&self, a: &mut Worksheet, e: &Estilos, p: &Pacote, refs: &mut Refs) -> Feito {
        const ABA: &str = "Pendências";
        self.cabecalho(a, e, ABA, 4)?;
        for (c, w) in [22, 46, 70, 18, 18].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        a.set_landscape();
        paragrafo(a, 3, 4, 170, "O que ainda falta para aprovar o mês. Os valores não se somam: o mesmo dinheiro pode aparecer em mais de um item.", &e.paragrafo)?;
        for (c, t) in ["De onde vem", "O que falta", "Detalhe", "Valor", "Onde resolver"].into_iter().enumerate() {
            a.write_string_with_format(4, c as u16, t, if c == 3 { &e.cab_num } else if c == 4 { &e.cab_recuo } else { &e.cab })?;
        }
        let mut l = 5u32;
        if p.pendencias.is_empty() {
            texto(a, l, 1, "Nada pendente: o mês está pronto para aprovar.", &e.sub)?;
            l += 1;
        }
        for x in &p.pendencias {
            let origem = match x.origem {
                "sem_lancamento" => "Mês sem lançamento",
                "sem_grupo" => "Conta sem linha da DRE",
                _ => "Checklist",
            };
            texto(a, l, 0, origem, &e.suave)?;
            texto(a, l, 1, &x.titulo, &e.texto)?;
            texto(a, l, 2, &x.detalhe, &e.texto)?;
            if x.centavos > 0 {
                a.write_number_with_format(l, 3, x.centavos as f64 / 100.0, &e.dinheiro)?;
            } else {
                a.write_string_with_format(l, 3, "—", &e.traco)?;
            }
            texto(a, l, 4, &format!("aba {}", aba_do_link(x.link)), &e.recuo)?;
            l += 1;
        }
        let ult = l;
        let n = p.pendencias.len() as f64;
        rodape(a, e, l, (4, 1, 3), ("Itens pendentes", &format!("=COUNTA(B6:B{ult})-COUNTIF(B6:B{ult},\"Nada pendente*\")"), n), &e.dinheiro.clone().set_num_format("0"))?;
        let maior = p.pendencias.iter().map(|x| x.centavos).max().unwrap_or(0) as f64 / 100.0;
        rodape(a, e, l + 1, (4, 1, 3), ("Maior valor pendente", &format!("=MAX(0,D6:D{ult})"), maior), &e.dinheiro)?;
        refs.pend_qtd = Some(Ref { endereco: em(ABA, l, 3), valor: n });
        a.set_freeze_panes(5, 0)?;
        Ok(())
    }

    pub(super) fn aba_checklist(&self, a: &mut Worksheet, e: &Estilos, p: &Pacote, refs: &mut Refs) -> Feito {
        const ABA: &str = "Checklist";
        self.cabecalho(a, e, ABA, 7)?;
        for (c, w) in [44, 18, 20, 12, 30, 18, 60, 16].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        a.set_landscape();
        for (c, t) in ["Item", "Situação", "Responsável", "Prazo", "Concluído por", "Concluído em", "Conferência ou nota", "Valor em jogo"].into_iter().enumerate() {
            a.write_string_with_format(4, c as u16, t, if c == 7 { &e.cab_num } else { &e.cab })?;
        }
        let mut l = 5u32;
        for i in &p.checklist {
            let sit = match i.situacao {
                "feito" => "feito",
                "nao_se_aplica" => "não se aplica",
                "ressalva" => "feito com ressalva",
                "sem_extrato" => "sem extrato",
                _ if i.atrasado => "pendente (atrasado)",
                _ => "pendente",
            };
            texto(a, l, 0, &i.titulo, &e.texto)?;
            texto(a, l, 1, sit, &e.suave)?;
            texto(a, l, 2, i.responsavel.as_deref().unwrap_or("—"), &e.texto)?;
            texto(a, l, 3, &dia(&i.prazo), &e.texto)?;
            texto(a, l, 4, i.concluido_por.as_deref().unwrap_or("—"), &e.texto)?;
            texto(a, l, 5, &i.concluido_em.as_deref().map(data_hora).unwrap_or_else(|| "—".into()), &e.texto)?;
            let nota = [i.verificacao.as_ref().map(|v| v.detalhe.clone()), i.nota.clone()].into_iter().flatten().filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join(" · ");
            texto(a, l, 6, if nota.is_empty() { "—" } else { &nota }, &e.suave)?;
            match i.verificacao.as_ref().filter(|v| v.centavos > 0) {
                Some(v) => {
                    a.write_number_with_format(l, 7, v.centavos as f64 / 100.0, &e.dinheiro)?;
                }
                None => {
                    a.write_string_with_format(l, 7, "—", &e.traco)?;
                }
            }
            l += 1;
        }
        let ult = l;
        let total = p.checklist.len() as f64;
        let pendentes = p.checklist.iter().filter(|i| matches!(i.situacao, "pendente" | "sem_extrato")).count() as f64;
        let n = e.dinheiro.clone().set_num_format("0");
        rodape(a, e, l, (7, 0, 1), ("Itens no checklist", &format!("=COUNTA(A6:A{ult})"), total), &n)?;
        rodape(a, e, l + 1, (7, 0, 1), ("Concluídos", &format!("=B{}-COUNTIF(B6:B{ult},\"pendente*\")-COUNTIF(B6:B{ult},\"sem extrato\")", l + 1), total - pendentes), &n)?;
        refs.check_total = Some(Ref { endereco: em(ABA, l, 1), valor: total });
        refs.check_feitos = Some(Ref { endereco: em(ABA, l + 1, 1), valor: total - pendentes });
        a.set_freeze_panes(5, 0)?;
        Ok(())
    }

    pub(super) fn aba_obrigacoes(&self, a: &mut Worksheet, e: &Estilos, p: &Pacote, refs: &mut Refs) -> Feito {
        const ABA: &str = "Obrigações";
        self.cabecalho(a, e, ABA, 7)?;
        for (c, w) in [34, 14, 14, 20, 22, 30, 30, 18].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        a.set_landscape();
        paragrafo(a, 3, 7, 190, &format!("Guias que vencem em {} (calendário pelo regime do cliente). O valor é o digitado pelo escritório ao enviar a guia.", mes_longo(&p.mes_guias)), &e.paragrafo)?;
        for (c, t) in ["Obrigação", "Competência", "Vencimento", "Responsável", "Situação", "Enviada", "Aberta pelo cliente", "Valor da guia"].into_iter().enumerate() {
            a.write_string_with_format(4, c as u16, t, if c == 7 { &e.cab_num } else { &e.cab })?;
        }
        let mut l = 5u32;
        let mut linha_das = None;
        if p.guias.is_empty() {
            texto(a, l, 0, "Nenhuma guia no calendário deste mês.", &e.sub)?;
            l += 1;
        }
        for g in &p.guias {
            let sit = match g.situacao {
                "a_gerar" => "a gerar",
                "enviada" => "enviada",
                "aberta" => "aberta",
                _ => "paga",
            };
            texto(a, l, 0, &g.nome, &e.texto)?;
            texto(a, l, 1, &g.competencia, &e.texto)?;
            texto(a, l, 2, &dia(&g.vencimento), &e.texto)?;
            texto(a, l, 3, g.responsavel.as_deref().unwrap_or("—"), &e.texto)?;
            texto(a, l, 4, &if g.atrasada { format!("{sit} (atrasada)") } else { sit.to_string() }, &e.suave)?;
            let enviada = match (&g.enviada_em, &g.enviada_por) {
                (Some(em_), por) => format!("{} {}", data_hora(em_), por.as_deref().map(|p| format!("por {p}")).unwrap_or_default()),
                _ => "—".into(),
            };
            texto(a, l, 5, enviada.trim(), &e.texto)?;
            texto(a, l, 6, &g.aberta_em.as_deref().map(|d| format!("{} ({}×)", data_hora(d), g.aberturas)).unwrap_or_else(|| "—".into()), &e.texto)?;
            match g.valor {
                Some(v) => {
                    a.write_number_with_format(l, 7, v, &e.dinheiro)?;
                    if g.chave == "das" {
                        linha_das = Some((l, v));
                    }
                }
                None => {
                    a.write_string_with_format(l, 7, "—", &e.traco)?;
                }
            }
            l += 1;
        }
        let ult = l;
        let a_gerar = p.guias.iter().filter(|g| g.situacao == "a_gerar").count() as f64;
        rodape(a, e, l, (7, 0, 7), ("Guias a gerar", &format!("=COUNTIF(E6:E{ult},\"a gerar*\")"), a_gerar), &e.dinheiro.clone().set_num_format("0"))?;
        refs.guias_a_gerar = Some(Ref { endereco: em(ABA, l, 7), valor: a_gerar });
        // a guia do DAS confere com a conta do motor
        if let (Some((lg, v)), Some(das)) = (linha_das, &refs.das) {
            rodape(a, e, l + 1, (7, 0, 7), ("DAS calculado (aba Impostos)", &format!("={}", das.endereco), das.valor), &e.dinheiro)?;
            rodape(a, e, l + 2, (7, 0, 7), ("Diferença entre a guia do DAS e a conta", &format!("=ROUND(H{}-H{},2)", lg + 1, l + 2), arred2(v - das.valor)), &e.dinheiro)?;
        }
        a.set_freeze_panes(5, 0)?;
        Ok(())
    }

    /// Os pontos de atenção do mês (a mesma lista vai para o PDF), com onde achar no Excel.
    pub fn pontos_de_atencao(&self) -> Vec<Ponto> {
        let mut v = Vec::new();
        if let Some(p) = &self.pacote
            && let Some(r) = &p.revisao
        {
            for (tipo, linha) in [("Decidi", &r.decidi), ("Supus", &r.supus), ("Olhe aqui", &r.olhe)] {
                for parte in &linha.partes {
                    let aba = if parte.texto.contains("extrato") { "Conciliação" } else { aba_do_link(parte.link) };
                    v.push(Ponto { tipo, texto: parte.texto.clone(), centavos: parte.centavos, onde: format!("aba {aba}") });
                }
                if linha.partes.is_empty() && !linha.detalhe.is_empty() {
                    v.push(Ponto { tipo, texto: linha.detalhe.clone(), centavos: 0, onde: "—".into() });
                }
            }
        }
        for x in &self.explicacao.alertas {
            let s = match x.severidade {
                Severidade::Alta => "Alerta alto",
                Severidade::Media => "Alerta médio",
                Severidade::Baixa => "Alerta baixo",
            };
            v.push(Ponto { tipo: s, texto: format!("{}: {}", x.titulo, x.detalhe), centavos: 0, onde: "aba Resumo, Pontos de atenção".into() });
        }
        if let Some(d) = self.mudou_depois() {
            v.push(Ponto { tipo: "Mudou depois", texto: self.aviso_mudou("O Excel", d), centavos: (d * 100.0).round() as i64, onde: "aba Lançamentos, linha Diferença".into() });
        }
        if let Some(Ok(d)) = self.pacote.as_ref().map(|p| &p.das) {
            for t in d.est.avisos.iter().skip(1) {
                v.push(Ponto { tipo: "Imposto", texto: t.clone(), centavos: 0, onde: "aba Impostos, Avisos".into() });
            }
        }
        v
    }

    /// A aba que abre o arquivo: o que é o pacote, os números do mês puxados das outras abas e o que conferir em cada uma.
    pub(super) fn aba_como_ler(&self, a: &mut Worksheet, e: &Estilos, linha_resultado: u32, refs: &Refs) -> Feito {
        self.cabecalho(a, e, "Como ler", 2)?;
        for (c, w) in [44, 22, 90].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        paragrafo(
            a,
            3,
            2,
            150,
            "Pacote de revisão montado pela Ledvia. Números calculados pelo código; a IA só escreve o texto. Cada total é uma fórmula viva que puxa das outras abas: confira por cima e clique no nome da aba para ir até ela.",
            &e.paragrafo,
        )?;
        a.write_string_with_format(5, 0, "Números do mês", &e.cab)?;
        a.write_string_with_format(5, 1, mes_curto(&self.metricas.competencia), &e.cab_num)?;
        a.write_string_with_format(5, 2, "Onde conferir", &e.cab_recuo)?;
        let n = e.dinheiro.clone().set_num_format("0");
        let resultado = Ref { endereco: format!("'DRE'!C{linha_resultado}"), valor: self.metricas.resultado };
        let receita = Ref { endereco: "'Resumo'!B6".into(), valor: self.metricas.receita };
        let linhas: Vec<(&str, Option<&Ref>, &Format, &str, &str)> = vec![
            ("Receita do mês", Some(&receita), &e.dinheiro, "Resumo", "Resumo, primeira linha"),
            ("Resultado do mês", Some(&resultado), &e.total_dinheiro, "DRE", "DRE, linha Resultado"),
            ("DAS estimado", refs.das.as_ref(), &e.dinheiro, "Impostos", "Impostos, linha DAS estimado"),
            ("Extrato sem lançamento no sistema", refs.conc_sem.as_ref(), &e.dinheiro, "Conciliação", "Conciliação, abaixo do total"),
            ("Diferença do extrato sem explicação", refs.conc_sobra.as_ref(), &e.dinheiro, "Conciliação", "Conciliação: deve ser zero"),
            ("Efeito dos ajustes aprovados", refs.aj_valendo.as_ref(), &e.dinheiro, "Ajustes", "Ajustes, abaixo da lista"),
            ("Efeito dos ajustes a decidir", refs.aj_decidir.as_ref(), &e.dinheiro, "Ajustes", "Ajustes, última linha"),
            ("Pendências para aprovar", refs.pend_qtd.as_ref(), &n, "Pendências", "Pendências, abaixo da lista"),
            ("Itens do checklist concluídos", refs.check_feitos.as_ref(), &n, "Checklist", "Checklist, abaixo da lista"),
            ("Itens no checklist", refs.check_total.as_ref(), &n, "Checklist", "Checklist, abaixo da lista"),
            ("Guias a gerar", refs.guias_a_gerar.as_ref(), &n, "Obrigações", "Obrigações, abaixo da lista"),
        ];
        let mut l = 6u32;
        for (rotulo, r, f, aba, onde) in linhas {
            let Some(r) = r else { continue };
            texto(a, l, 0, rotulo, if aba == "DRE" { &e.total } else { &e.texto })?;
            formula(a, l, 1, &format!("={}", r.endereco), r.valor, f)?;
            a.write_url_with_format(l, 2, rust_xlsxwriter::Url::new(format!("internal:'{aba}'!A1")).set_text(onde), &e.recuo.clone().set_font_color("#0F4D3A").set_underline(rust_xlsxwriter::FormatUnderline::Single))?;
            l += 1;
        }
        l += 1;
        a.write_string_with_format(l, 0, "Aba", &e.cab)?;
        a.write_blank(l, 1, &e.cab)?;
        a.write_string_with_format(l, 2, "O que conferir", &e.cab_recuo)?;
        l += 1;
        for (aba, oque) in ABAS_GUIA {
            a.write_url_with_format(l, 0, rust_xlsxwriter::Url::new(format!("internal:'{aba}'!A1")).set_text(aba), &e.texto.clone().set_font_color("#0F4D3A").set_underline(rust_xlsxwriter::FormatUnderline::Single))?;
            a.merge_range(l, 1, l, 2, "", &e.recuo)?;
            texto(a, l, 1, oque, &e.recuo)?;
            a.set_row_height(l, 30)?;
            l += 1;
        }
        let pontos = self.pontos_de_atencao();
        if !pontos.is_empty() {
            l += 1;
            a.write_string_with_format(l, 0, "Pontos de atenção do mês", &e.cab)?;
            a.write_string_with_format(l, 1, "Valor", &e.cab_num)?;
            a.write_string_with_format(l, 2, "O que é e onde achar", &e.cab_recuo)?;
            l += 1;
            for p in pontos {
                texto(a, l, 0, p.tipo, &e.texto)?;
                if p.centavos != 0 {
                    a.write_number_with_format(l, 1, p.centavos as f64 / 100.0, &e.dinheiro)?;
                } else {
                    a.write_string_with_format(l, 1, "—", &e.traco)?;
                }
                texto(a, l, 2, &format!("{} ({})", p.texto, p.onde), &e.recuo)?;
                l += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
    use std::io::Cursor;

    const ABAS: [&str; 11] = ["Como ler", "Resumo", "DRE", "Impostos", "Conciliação", "Ajustes", "Pendências", "Checklist", "Obrigações", "O que mudou", "Lançamentos"];

    fn agora() -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap().and_hms_opt(9, 0, 0).unwrap()
    }

    async fn relatorio(pool: &SqlitePool, id: i64, comp: &str, revisado: bool) -> Relatorio {
        Relatorio {
            escritorio: "Contabilidade Exemplo".into(),
            logo: None,
            cliente: "Padaria Pão Dourado Ltda".into(),
            cnpj: None,
            revisado: revisado.then(|| ("Ana".into(), "2026-12-05 14:32:10".into())),
            metricas: crate::metricas::fechamento(pool, id, comp).await.unwrap(),
            explicacao: Explicacao {
                resumo_executivo: "Mês estável.".into(),
                destaques: vec![],
                alertas: vec![motor::explicacao::Alerta { severidade: Severidade::Alta, titulo: "Aluguel".into(), detalhe: "subiu 30%".into(), acao_sugerida: String::new() }],
                perguntas_para_o_cliente: vec![],
                pendencias: vec![],
            },
            base: base(pool, id, comp).await.unwrap().unwrap(),
            pacote: Some(carregar(pool, id, comp, agora()).await.unwrap()),
        }
    }

    type Livro = Xlsx<Cursor<Vec<u8>>>;

    /// (valor, fórmula) da célula da coluna `col` na linha cujo rótulo (coluna `cr`) começa com `rotulo`.
    fn celula(l: &mut Livro, aba: &str, cr: u32, rotulo: &str, col: u32) -> (f64, String) {
        let v = l.worksheet_range(aba).unwrap();
        let f = l.worksheet_formula(aba).unwrap();
        let (i0, j0) = v.start().unwrap();
        let (fi, fj) = f.start().unwrap_or((0, 0));
        let linha = (i0..=v.end().unwrap().0)
            .find(|i| matches!(v.get_value((*i, cr)), Some(Data::String(s)) if s.starts_with(rotulo)))
            .unwrap_or_else(|| panic!("{aba}: sem {rotulo}"));
        let _ = j0;
        let Some(Data::Float(n)) = v.get_value((linha, col)) else { panic!("{aba} {rotulo}: {:?}", v.get_value((linha, col))) };
        let formula = if linha >= fi && col >= fj { f.get((( linha - fi) as usize, (col - fj) as usize)).cloned().unwrap_or_default() } else { String::new() };
        (*n, formula)
    }

    fn arred(v: f64) -> f64 {
        (v * 100.0).round() / 100.0
    }

    /// Refaz a conta da aba Impostos só com as células do arquivo, como o Excel faria.
    fn recalcular_das(l: &mut Livro) -> (f64, usize, f64) {
        let v = l.worksheet_range("Impostos").unwrap();
        let num = |i: u32, j: u32| match v.get_value((i, j)) {
            Some(Data::Float(n)) => *n,
            _ => 0.0,
        };
        let achar = |t: &str| (0..=v.end().unwrap().0).find(|i| matches!(v.get_value((*i, 0)), Some(Data::String(s)) if s.starts_with(t))).unwrap();
        let (ini, tot) = (6, achar("Soma da janela"));
        let (vendas12, dev12): (f64, f64) = ((ini..tot).map(|i| num(i, 1)).sum(), (ini..tot).map(|i| num(i, 2)).sum());
        let n = num(achar("Meses na conta"), 1);
        let base = (arred(num(achar("Vendas do mês"), 1) - num(achar("Devoluções de venda"), 1) - num(achar("Saldo de devolução"), 1))).max(0.0);
        let rbt = match n as i64 {
            12 => arred(vendas12 - dev12).max(0.0),
            1..=11 => (vendas12 - dev12).max(0.0) / n * 12.0,
            _ => num(achar("RBT12"), 1),
        };
        let t0 = achar("1ª faixa");
        let faixa = ((0..6).filter(|k| num(t0 + k, 1) < rbt).count() + 1).min(6);
        let (nom, parc) = (num(t0 + faixa as u32 - 1, 2), num(t0 + faixa as u32 - 1, 3));
        let ef = if rbt <= 0.0 { nom } else { (rbt * nom - parc) / rbt };
        (arred(base * ef), faixa, rbt)
    }

    fn tem(l: &mut Livro, aba: &str, t: &str) -> bool {
        l.worksheet_range(aba).unwrap().used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s.contains(t)))
    }

    /// As strings que o PDF mostra (literais e hexadecimais), já sem os escapes.
    fn textos_do_pdf(pdf: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < pdf.len() {
            match pdf[i] {
                b'(' => {
                    i += 1;
                    while i < pdf.len() && pdf[i] != b')' {
                        if pdf[i] == b'\\' && i + 1 < pdf.len() {
                            i += 1;
                            if pdf[i].is_ascii_digit() {
                                let fim = (i + 3).min(pdf.len());
                                let k = (i..fim).take_while(|k| pdf[*k].is_ascii_digit()).count();
                                out.push(u8::from_str_radix(std::str::from_utf8(&pdf[i..i + k]).unwrap(), 8).unwrap_or(b'?'));
                                i += k;
                                continue;
                            }
                        }
                        out.push(pdf[i]);
                        i += 1;
                    }
                    out.push(b'\n');
                }
                b'<' if pdf.get(i + 1) != Some(&b'<') => {
                    let fim = pdf[i..].iter().position(|b| *b == b'>').map_or(pdf.len(), |k| i + k);
                    if let Ok(h) = std::str::from_utf8(&pdf[i + 1..fim])
                        && h.len() % 2 == 0
                        && h.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        out.extend((0..h.len()).step_by(2).map(|k| u8::from_str_radix(&h[k..k + 2], 16).unwrap()));
                        out.push(b'\n');
                    }
                    i = fim;
                }
                _ => {}
            }
            i += 1;
        }
        out
    }

    fn no_pdf(pdf: &[u8], t: &str) -> bool {
        let (texto, b) = (textos_do_pdf(pdf), guia::winansi(t));
        texto.windows(b.len()).any(|w| w == b.as_slice())
    }

    #[tokio::test]
    async fn pacote_completo_bate_com_o_motor_e_marca_a_previa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let id = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let motor_das = crate::simples::estimar(&pool, id, "2026-11", None).await.unwrap();
        for revisado in [false, true] {
            let r = relatorio(&pool, id, "2026-11", revisado).await;
            let mut l: Livro = open_workbook_from_rs(Cursor::new(r.xlsx().unwrap())).unwrap();
            assert_eq!(l.sheet_names(), ABAS);
            for aba in ABAS {
                assert_eq!(tem(&mut l, aba, PREVIA), !revisado, "{aba}: prévia só no mês não aprovado");
            }
            // DAS: fórmulas vivas, valor do motor gravado e a conta refeita com as células
            let (das, f) = celula(&mut l, "Impostos", 0, "DAS estimado", 1);
            assert_eq!(das, motor_das.das_estimado);
            assert!(f.contains("ROUND(") && f.contains('*'), "{f}");
            for (rotulo, pedaco) in [("RBT12", "B"), ("Faixa", "COUNTIF"), ("Alíquota nominal", "INDEX"), ("Parcela a deduzir", "INDEX"), ("Alíquota efetiva", "IF("), ("Receita do mês", "MAX(")] {
                let (_, f) = celula(&mut l, "Impostos", 0, rotulo, 1);
                assert!(f.contains(pedaco), "{rotulo}: {f}");
            }
            assert_eq!(celula(&mut l, "Impostos", 0, "RBT12", 1).0, motor_das.rbt12);
            assert_eq!(celula(&mut l, "Impostos", 0, "Faixa", 1).0, motor_das.faixa as f64);
            let (refeito, faixa, rbt) = recalcular_das(&mut l);
            assert_eq!((refeito, faixa), (motor_das.das_estimado, motor_das.faixa));
            assert!((rbt - motor_das.rbt12).abs() < 0.01);
            // as vendas do mês vêm da DRE
            assert!(celula(&mut l, "Impostos", 0, "Vendas do mês", 1).1.contains("'DRE'!C"));
            // conciliação: a diferença fecha com as explicações
            let (sobra, f) = celula(&mut l, "Conciliação", 2, "Diferença sem explicação", 5);
            assert_eq!(sobra, 0.0);
            assert!(f.starts_with("ROUND(F") || f.starts_with("=ROUND(F"), "{f}");
            assert!(celula(&mut l, "Conciliação", 2, "Sem lançamento", 5).1.contains("SUMIF"));
            // ajustes ligados à DRE
            let (res, f) = celula(&mut l, "Ajustes", 2, "Resultado na DRE", 5);
            assert_eq!(res, r.metricas.resultado);
            assert!(f.contains("'DRE'!C"), "{f}");
            let (valendo, _) = celula(&mut l, "Ajustes", 2, "Efeito dos ajustes aprovados", 5);
            assert_eq!(celula(&mut l, "Ajustes", 2, "Resultado sem os ajustes", 5).0, arred(res - valendo));
            // Como ler puxa das outras abas
            let (v, f) = celula(&mut l, "Como ler", 0, "DAS estimado", 1);
            assert_eq!(v, motor_das.das_estimado);
            assert!(f.contains("'Impostos'!B"), "{f}");
            let (v, f) = celula(&mut l, "Como ler", 0, "Resultado do mês", 1);
            assert_eq!(v, r.metricas.resultado);
            assert!(f.contains("'DRE'!C"), "{f}");
            let p = r.pacote.as_ref().unwrap();
            assert_eq!(celula(&mut l, "Como ler", 0, "Itens no checklist", 1).0, p.checklist.len() as f64);
            assert_eq!(celula(&mut l, "Pendências", 1, "Itens pendentes", 3).0, p.pendencias.len() as f64);
            assert!(celula(&mut l, "Checklist", 0, "Concluídos", 1).1.contains("COUNTIF"));
            assert!(celula(&mut l, "Obrigações", 0, "Guias a gerar", 7).1.contains("COUNTIF"));
            for (aba, _) in ABAS_GUIA {
                assert!(tem(&mut l, "Como ler", aba), "{aba}");
            }
            // o guia em PDF
            let pdf = r.guia_pdf();
            assert!(pdf.starts_with(b"%PDF"));
            for t in ["Guia de leitura do fechamento", "Resumo do mês", "O que conferir em cada aba do Excel", "Pontos de atenção do mês", guia::RODAPE, "Conciliação", "Impostos", &formatar_reais(motor_das.das_estimado), "Aluguel: subiu 30%"] {
                assert!(no_pdf(&pdf, t), "PDF sem {t}");
            }
            assert_eq!(no_pdf(&pdf, "PRÉVIA"), !revisado);
            assert_eq!(no_pdf(&pdf, "Aprovado por Ana em 05/12/2026 14:32"), revisado);
            // o .zip leva os dois
            let mut z = zip::ZipArchive::new(Cursor::new(r.zip().unwrap())).unwrap();
            let nomes: Vec<String> = z.file_names().filter_map(|n| n.ok().map(|n| n.to_string())).collect();
            let sufixo = if revisado { "2026-11" } else { "2026-11-previa" };
            assert!(nomes.contains(&format!("fechamento-padaria-pao-dourado-ltda-{sufixo}.xlsx")), "{nomes:?}");
            assert!(nomes.contains(&format!("guia-de-leitura-padaria-pao-dourado-ltda-{sufixo}.pdf")), "{nomes:?}");
            let mut b = vec![];
            std::io::Read::read_to_end(&mut z.by_name(&format!("guia-de-leitura-padaria-pao-dourado-ltda-{sufixo}.pdf")).unwrap(), &mut b).unwrap();
            assert!(b.starts_with(b"%PDF"));
        }
    }

    /// Receita alta nos 12 meses leva a outra faixa; a conta do arquivo continua igual à do motor.
    #[tokio::test]
    async fn faixa_acima_da_primeira_e_inicio_de_atividade() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let id = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        sqlx::query(
            "INSERT INTO lancamentos (cliente_id, fonte_id, id_externo, tipo, categoria_id, descricao, data_competencia, valor, status)
             SELECT cliente_id, fonte_id, 'grande-' || ?2, 'receita', categoria_id, 'Venda grande', ?2, 433333.37, 'quitado' FROM lancamentos
             WHERE cliente_id = ?1 AND categoria_id IN (SELECT id FROM categorias WHERE grupo_dre = 'receita_bruta') LIMIT 1",
        )
        .bind(id)
        .bind("2026-06-15")
        .execute(&pool)
        .await
        .unwrap();
        let motor_das = crate::simples::estimar(&pool, id, "2026-11", None).await.unwrap();
        assert!(motor_das.faixa > 1, "faixa {}", motor_das.faixa);
        let r = relatorio(&pool, id, "2026-11", false).await;
        let mut l: Livro = open_workbook_from_rs(Cursor::new(r.xlsx().unwrap())).unwrap();
        assert_eq!(celula(&mut l, "Impostos", 0, "DAS estimado", 1).0, motor_das.das_estimado);
        assert_eq!(celula(&mut l, "Impostos", 0, "Parcela a deduzir", 1).0, motor_das.parcela_deduzir);
        assert_eq!(recalcular_das(&mut l).0, motor_das.das_estimado);
        assert!(tem(&mut l, "Impostos", &format!("{}ª faixa (a do mês)", motor_das.faixa)));

        // início de atividade: só os meses desde a abertura, média × 12
        sqlx::query("UPDATE clientes SET data_abertura = '2026-07-01' WHERE id = ?").bind(id).execute(&pool).await.unwrap();
        sqlx::query("DELETE FROM lancamentos WHERE cliente_id = ? AND data_competencia < '2026-07-01'").bind(id).execute(&pool).await.unwrap();
        let motor_das = crate::simples::estimar(&pool, id, "2026-11", None).await.unwrap();
        assert!((1..12).contains(&motor_das.meses_base), "{}", motor_das.meses_base);
        let r = relatorio(&pool, id, "2026-11", false).await;
        let mut l: Livro = open_workbook_from_rs(Cursor::new(r.xlsx().unwrap())).unwrap();
        assert!(celula(&mut l, "Impostos", 0, "RBT12", 1).1.contains("*12"));
        assert_eq!(recalcular_das(&mut l).0, motor_das.das_estimado);
    }

    #[tokio::test]
    async fn fora_do_simples_explica_e_nao_quebra() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let id = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[1].id;
        let r = relatorio(&pool, id, "2026-11", true).await;
        assert!(r.pacote.as_ref().unwrap().das.is_err());
        let mut l: Livro = open_workbook_from_rs(Cursor::new(r.xlsx().unwrap())).unwrap();
        assert!(tem(&mut l, "Impostos", "só para o Simples Nacional"));
        assert!(!tem(&mut l, "Como ler", "DAS estimado"));
        assert!(r.guia_pdf().starts_with(b"%PDF"));
    }
}
