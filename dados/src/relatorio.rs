//! Relatório do fechamento em Excel: Resumo, DRE, O que mudou e Lançamentos.
//!
//! Nada é recalculado aqui. Os números são os que a tela mostra (as métricas
//! gravadas no fechamento e `causas::por_que_mudou`); os totais vão como fórmula,
//! com o valor da tela gravado junto. Texto que veio do cliente entra sempre como
//! texto: `=HYPERLINK(...)` numa descrição não vira fórmula.

use rust_xlsxwriter::{DocProperties, ExcelDateTime, Format, FormatAlign, FormatBorder, Formula, Image, Workbook, Worksheet, XlsxError};
use sqlx::SqlitePool;

use crate::causas::PorQueMudou;
use crate::metricas::MetricasFechamento;
use crate::util::{arred2, competencia_anterior, formatar_reais, intervalo_mes, parse_competencia, qtd};
use motor::explicacao::{Explicacao, Severidade};

pub(crate) mod guia;
mod pacote;
mod pgdas;
pub use pacote::{ABAS_GUIA, Pacote, Ponto, carregar as carregar_pacote};
pub use pgdas::nome_documento;

/// Aparece em todas as abas (e em todas as páginas impressas) do mês não aprovado.
pub const PREVIA: &str = "Prévia, ainda não revisada pelo contador";

/// Limite de linhas de uma planilha do Excel, com folga para cabeçalho e totais.
const MAX_LANCAMENTOS: usize = 1_000_000;

/// Espaço do logo no topo de cada aba, em pixels.
const LOGO: (u32, u32) = (180, 48);

pub struct Relatorio {
    pub escritorio: String,
    /// PNG ou JPEG já conferido por `marca::conferir_logo`.
    pub logo: Option<Vec<u8>>,
    pub cliente: String,
    pub cnpj: Option<String>,
    /// Quem aprovou e quando; `None` = prévia.
    pub revisado: Option<(String, String)>,
    pub metricas: MetricasFechamento,
    pub explicacao: Explicacao,
    pub base: Base,
    /// As abas do pacote de revisão (Como ler, Impostos, Conciliação...). `None` = só as quatro de antes.
    pub pacote: Option<Pacote>,
}

/// O que não está gravado no fechamento e sai da base na hora.
pub struct Base {
    pub por_que: PorQueMudou,
    pub lancamentos: Vec<Lancamento>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct Lancamento {
    pub data_competencia: String,
    pub descricao: Option<String>,
    pub contraparte: Option<String>,
    pub categoria: Option<String>,
    /// Linha da DRE (`receita_bruta`, `custos`, `nao_classificado_despesa`…).
    pub linha: String,
    pub tipo: String,
    pub valor: f64,
}

/// A linha entra somando no resultado? (as demais subtraem)
fn soma(grupo: &str) -> bool {
    motor::classificar::sinal_da_linha(grupo) == 1
}

fn com_sinal(linhas: impl Iterator<Item = (String, f64)>) -> f64 {
    arred2(linhas.map(|(g, v)| if soma(&g) { v } else { -v }).sum())
}

/// Causas e lançamentos do mês. `None` = competência inválida.
pub async fn base(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<Base>, sqlx::Error> {
    let Some((ini, fim)) = intervalo_mes(competencia) else { return Ok(None) };
    let Some(por_que) = crate::causas::por_que_mudou(pool, cliente_id, competencia).await? else { return Ok(None) };
    // mesma base da DRE e do recibo: sem cancelados e sem o grupo não operacional
    let lancamentos = sqlx::query_as(
        "SELECT l.data_competencia, l.descricao, p.nome AS contraparte, c.nome AS categoria,
                CASE WHEN COALESCE(c.grupo_dre, 'nao_classificado') = 'nao_classificado'
                     THEN 'nao_classificado_' || l.tipo ELSE c.grupo_dre END AS linha,
                l.tipo, l.valor
         FROM lancamentos l LEFT JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes p ON p.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.status <> 'cancelado' AND l.data_competencia >= ? AND l.data_competencia < ?
           AND COALESCE(c.grupo_dre, '') <> 'nao_operacional'
         ORDER BY l.data_competencia, l.id",
    )
    .bind(cliente_id)
    .bind(ini)
    .bind(fim)
    .fetch_all(pool)
    .await?;
    Ok(Some(Base { por_que, lancamentos }))
}

const MESES: [&str; 12] =
    ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

fn mes_longo(c: &str) -> String {
    parse_competencia(c).map(|(a, m)| format!("{} de {a}", MESES[m as usize - 1])).unwrap_or_else(|| c.into())
}

fn mes_curto(c: &str) -> String {
    parse_competencia(c).map(|(a, m)| format!("{}/{a}", MESES[m as usize - 1].chars().take(3).collect::<String>())).unwrap_or_else(|| c.into())
}

/// "2026-12-05 14:32:10" → "05/12/2026 14:32", como na tela.
fn data_hora(d: &str) -> String {
    match (d.get(0..4), d.get(5..7), d.get(8..10), d.get(11..16)) {
        (Some(a), Some(m), Some(dia), Some(h)) => format!("{dia}/{m}/{a} {h}"),
        _ => d.into(),
    }
}

/// Nome do arquivo, só com letras simples: `fechamento-padaria-pao-dourado-2026-11-previa.xlsx`.
pub fn nome_arquivo(cliente: &str, competencia: &str, previa: bool) -> String {
    let nome: String = crate::util::normalizar_texto(cliente).chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ').take(60).collect();
    let nome = nome.split_whitespace().collect::<Vec<_>>().join("-");
    format!("fechamento-{}-{competencia}{}.xlsx", if nome.is_empty() { "cliente" } else { &nome }, if previa { "-previa" } else { "" })
}

/// Nome do guia em PDF (`ext` = "pdf") ou do .zip do pacote (`ext` = "zip"), no mesmo padrão do Excel.
pub fn nome_do_pacote(cliente: &str, competencia: &str, previa: bool, ext: &str) -> String {
    let x = nome_arquivo(cliente, competencia, previa);
    let resto = x.trim_start_matches("fechamento-").trim_end_matches(".xlsx");
    if ext == "pdf" { format!("guia-de-leitura-{resto}.pdf") } else { format!("pacote-de-revisao-{resto}.{ext}") }
}

/// Texto que cabe numa célula: sem caracteres de controle e dentro do limite do Excel.
fn limpo(t: &str) -> String {
    t.chars().filter(|c| !c.is_control() || *c == '\n').take(16_000).collect()
}

const DINHEIRO: &str = "[$R$-416] #,##0.00;-[$R$-416] #,##0.00";

struct Estilos {
    titulo: Format,
    sub: Format,
    revisado: Format,
    previa: Format,
    aviso: Format,
    secao: Format,
    cab: Format,
    cab_num: Format,
    /// Texto logo depois de uma coluna de número: com recuo, para não encostar.
    cab_recuo: Format,
    recuo: Format,
    texto: Format,
    suave: Format,
    dinheiro: Format,
    pct: Format,
    traco: Format,
    data: Format,
    total: Format,
    total_dinheiro: Format,
    paragrafo: Format,
    logo: Option<Image>,
}

impl Estilos {
    fn novo(logo: Option<Image>) -> Self {
        let base = || Format::new().set_font_name("Calibri").set_font_size(11).set_align(FormatAlign::Top);
        let fio = |f: Format| f.set_border_bottom(FormatBorder::Hair).set_border_bottom_color("#C3D2CA");
        let cab = || base().set_bold().set_background_color("#E3EDE8").set_border_bottom(FormatBorder::Thin).set_border_bottom_color("#0F4D3A").set_text_wrap();
        // o total leva o traço duplo da marca (docs/MARCA.md)
        let total = || base().set_bold().set_border_top(FormatBorder::Thin).set_border_bottom(FormatBorder::Double).set_border_bottom_color("#0F4D3A");
        Estilos {
            titulo: base().set_font_size(16).set_bold().set_font_color("#0F4D3A"),
            sub: base().set_font_color("#46524C"),
            revisado: base().set_font_color("#46524C"),
            previa: base().set_bold().set_font_color("#8A4B00").set_background_color("#FBF1E3"),
            aviso: base().set_font_color("#8A4B00").set_text_wrap(),
            secao: base().set_font_size(12).set_bold(),
            cab: cab(),
            cab_num: cab().set_align(FormatAlign::Right),
            cab_recuo: cab().set_align(FormatAlign::Left).set_indent(1),
            recuo: fio(base()).set_text_wrap().set_font_color("#46524C").set_align(FormatAlign::Left).set_indent(1),
            texto: fio(base()).set_text_wrap(),
            suave: fio(base()).set_text_wrap().set_font_color("#46524C"),
            dinheiro: fio(base()).set_num_format(DINHEIRO),
            pct: fio(base()).set_num_format("+0.0%;-0.0%;0.0%"),
            traco: fio(base()).set_align(FormatAlign::Right),
            data: fio(base()).set_num_format("dd/mm/yyyy").set_align(FormatAlign::Left),
            total: total(),
            total_dinheiro: total().set_num_format(DINHEIRO),
            paragrafo: base().set_text_wrap(),
            logo,
        }
    }
}

type Feito = Result<(), XlsxError>;

/// Texto de fora do sistema: sempre string. O apóstrofo invisível (quote prefix) impede que
/// o Excel transforme em fórmula se alguém editar a célula depois.
fn texto(a: &mut Worksheet, l: u32, c: u16, t: &str, f: &Format) -> Feito {
    let t = limpo(t);
    if t.starts_with(['=', '+', '-', '@']) {
        a.write_string_with_format(l, c, t, &f.clone().set_quote_prefix())?;
    } else {
        a.write_string_with_format(l, c, t, f)?;
    }
    Ok(())
}

/// Fórmula com o valor da tela gravado junto (para quem abre sem recalcular).
fn formula(a: &mut Worksheet, l: u32, c: u16, conta: &str, valor: f64, f: &Format) -> Feito {
    a.write_formula_with_format(l, c, Formula::new(conta).set_result(format!("{valor}")), f)?;
    Ok(())
}

/// Parágrafo na largura toda. Célula mesclada não ajusta a altura sozinha: estimamos pela largura.
fn paragrafo(a: &mut Worksheet, l: u32, ultima: u16, largura: usize, t: &str, f: &Format) -> Feito {
    let t = limpo(t);
    let linhas: usize = t.lines().map(|x| x.chars().count().div_ceil(largura).max(1)).sum();
    let f = if t.starts_with(['=', '+', '-', '@']) { f.clone().set_quote_prefix() } else { f.clone() };
    a.merge_range(l, 0, l, ultima, "", &f)?;
    a.write_string_with_format(l, 0, t, &f)?;
    a.set_row_height(l, (linhas.max(1) as f64 * 15.0).min(405.0))?;
    Ok(())
}

impl Relatorio {
    fn previa(&self) -> bool {
        self.revisado.is_none()
    }

    /// Os lançamentos de hoje não dão mais o resultado ou as linhas da DRE gravados (mudaram depois
    /// da aprovação). Devolve a diferença no resultado: zero quando só as linhas mudaram.
    fn mudou_depois(&self) -> Option<f64> {
        let mut hoje = crate::metricas::BaseDoMes::default();
        for l in &self.base.lancamentos {
            hoje.somar(&l.linha, l.tipo == "receita", (l.valor * 100.0).round() as i64);
        }
        let dre: Vec<(&str, f64)> = self.metricas.dre.iter().map(|d| (d.grupo.as_str(), d.valor)).collect();
        hoje.dre_mudou(self.metricas.resultado, &dre).then(|| arred2(self.base.por_que.resultado_atual - self.metricas.resultado))
    }

    /// Título, competência e situação: linhas 1 a 3 de toda aba, repetidas em cada página impressa.
    fn cabecalho(&self, a: &mut Worksheet, e: &Estilos, titulo: &str, ultima: u16) -> Feito {
        // o logo fica acima do título, na mesma linha: nada muda de lugar e o nome do cliente cabe inteiro
        match &e.logo {
            Some(logo) => {
                texto(a, 0, 0, &format!("{titulo} · {}", self.cliente), &e.titulo.clone().set_align(FormatAlign::Bottom))?;
                a.set_row_height_pixels(0, LOGO.1 + 40)?;
                a.insert_image_with_offset(0, 0, logo, 2, 4)?;
            }
            None => {
                texto(a, 0, 0, &format!("{titulo} · {}", self.cliente), &e.titulo)?;
                a.set_row_height(0, 24)?;
            }
        }
        let cnpj = self.cnpj.as_deref().filter(|c| !c.trim().is_empty()).map(|c| format!(" · CNPJ {}", crate::util::formatar_documento(c))).unwrap_or_default();
        texto(a, 1, 0, &format!("Preparado por {} · Fechamento de {}{cnpj}", self.escritorio, mes_longo(&self.metricas.competencia)), &e.sub)?;
        match &self.revisado {
            Some((por, em)) => texto(a, 2, 0, &format!("Revisado por {por} em {}", data_hora(em)), &e.revisado)?,
            None => {
                for c in 1..=ultima {
                    a.write_blank(2, c, &e.previa)?;
                }
                texto(a, 2, 0, PREVIA, &e.previa)?;
            }
        }
        a.set_repeat_rows(0, 2)?;
        a.set_paper_size(9).set_print_fit_to_pages(1, 0).set_margins(0.5, 0.5, 0.6, 0.7, 0.3, 0.3);
        a.set_footer(if self.previa() { format!("&L{PREVIA}&R&P/&N") } else { "&R&P/&N".to_string() });
        a.set_screen_gridlines(false);
        Ok(())
    }

    /// Resultado = Σ linhas que somam − Σ linhas que subtraem. Devolve a linha do total.
    fn aba_dre(&self, a: &mut Worksheet, e: &Estilos) -> Result<u32, XlsxError> {
        let m = &self.metricas;
        self.cabecalho(a, e, "DRE", 4)?;
        for (c, w) in [44, 12, 20, 20, 14].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        let anterior = competencia_anterior(&m.competencia).unwrap_or_default();
        a.write_string_with_format(4, 0, "Conta", &e.cab)?;
        a.write_string_with_format(4, 1, "No resultado", &e.cab)?;
        for (c, t) in [mes_curto(&m.competencia), mes_curto(&anterior), "Variação".into()].into_iter().enumerate() {
            a.write_string_with_format(4, c as u16 + 2, t, &e.cab_num)?;
        }
        let linhas_atual = com_sinal(m.dre.iter().map(|d| (d.grupo.clone(), d.valor)));
        let linhas_anterior = com_sinal(m.dre.iter().map(|d| (d.grupo.clone(), d.anterior)));
        // zero no mês calculado hoje. Sobra diferença no mês aprovado antes de o estorno abater a
        // conta, e quando o mês anterior mudou depois da aprovação deste
        let resultado_anterior = self.base.por_que.resultado_anterior;
        let ajuste = (arred2(m.resultado - linhas_atual), arred2(resultado_anterior - linhas_anterior));
        let mut l = 5u32;
        for d in &m.dre {
            a.write_string_with_format(l, 0, &d.rotulo, &e.texto)?;
            a.write_string_with_format(l, 1, if soma(&d.grupo) { "soma" } else { "subtrai" }, &e.suave)?;
            a.write_number_with_format(l, 2, d.valor, &e.dinheiro)?;
            a.write_number_with_format(l, 3, d.anterior, &e.dinheiro)?;
            match d.variacao_pct {
                Some(v) => formula(a, l, 4, &format!("=(C{0}-D{0})/ABS(D{0})", l + 1), v, &e.pct)?,
                None => {
                    a.write_string_with_format(l, 4, "—", &e.traco)?;
                }
            }
            l += 1;
        }
        if ajuste.0.abs() >= 0.005 || ajuste.1.abs() >= 0.005 {
            a.write_string_with_format(l, 0, "Estornos e lançamentos que mudaram depois", &e.texto)?;
            a.write_string_with_format(l, 1, "soma", &e.suave)?;
            a.write_number_with_format(l, 2, ajuste.0, &e.dinheiro)?;
            a.write_number_with_format(l, 3, ajuste.1, &e.dinheiro)?;
            a.write_blank(l, 4, &e.traco)?;
            l += 1;
        }
        a.write_string_with_format(l, 0, "Resultado", &e.total)?;
        a.write_blank(l, 1, &e.total)?;
        let conta = |c: char| format!("=ROUND(SUMIF(B6:B{l},\"soma\",{c}6:{c}{l})-SUMIF(B6:B{l},\"subtrai\",{c}6:{c}{l}),2)");
        formula(a, l, 2, &conta('C'), m.resultado, &e.total_dinheiro)?;
        formula(a, l, 3, &conta('D'), resultado_anterior, &e.total_dinheiro)?;
        a.write_blank(l, 4, &e.total)?;
        a.set_freeze_panes(5, 0)?;
        Ok(l + 1)
    }

    fn aba_mudou(&self, a: &mut Worksheet, e: &Estilos) -> Feito {
        let p = &self.base.por_que;
        self.cabecalho(a, e, "O que mudou", 3)?;
        for (c, w) in [44, 20, 50, 70].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        a.set_landscape();
        paragrafo(a, 3, 3, 170, &p.resumo, &e.paragrafo)?;
        if let Some(d) = self.mudou_depois() {
            paragrafo(a, 4, 3, 170, &self.aviso_mudou("Esta aba", d), &e.aviso)?;
        }
        a.write_string_with_format(5, 0, "Causa", &e.cab)?;
        a.write_string_with_format(5, 1, "Efeito no resultado", &e.cab_num)?;
        a.write_string_with_format(5, 2, "O que aconteceu", &e.cab_recuo)?;
        a.write_string_with_format(5, 3, "A conta", &e.cab)?;
        texto(a, 6, 0, &format!("Resultado de {}", mes_longo(&p.competencia_anterior)), &e.texto)?;
        a.write_number_with_format(6, 1, p.resultado_anterior, &e.dinheiro)?;
        a.write_blank(6, 2, &e.texto)?;
        a.write_blank(6, 3, &e.texto)?;
        let mut l = 7u32;
        for c in &p.causas {
            texto(a, l, 0, &c.titulo, &e.texto)?;
            a.write_number_with_format(l, 1, c.efeito, &e.dinheiro)?;
            texto(a, l, 2, &c.detalhe, &e.recuo)?;
            texto(a, l, 3, &c.passos.join("\n"), &e.suave)?;
            l += 1;
        }
        texto(a, l, 0, &format!("Resultado de {}", mes_longo(&p.competencia)), &e.total)?;
        formula(a, l, 1, &format!("=ROUND(SUM(B7:B{l}),2)"), p.resultado_atual, &e.total_dinheiro)?;
        a.write_blank(l, 2, &e.total)?;
        a.write_blank(l, 3, &e.total)?;
        a.set_freeze_panes(6, 0)?;
        Ok(())
    }

    fn aviso_mudou(&self, onde: &str, d: f64) -> String {
        if d.abs() < 0.005 {
            return format!(
                "Os lançamentos mudaram depois que este mês foi aprovado. {onde} usa os de agora: o resultado é o mesmo ({}), mas algum valor está em outra linha da DRE.",
                formatar_reais(self.metricas.resultado)
            );
        }
        format!(
            "Os lançamentos mudaram depois que este mês foi aprovado. {onde} usa os de agora e dá {} de diferença para o resultado aprovado ({}).",
            formatar_reais(d),
            formatar_reais(self.metricas.resultado)
        )
    }

    fn aba_lancamentos(&self, a: &mut Worksheet, e: &Estilos, linha_resultado: u32) -> Feito {
        self.cabecalho(a, e, "Lançamentos", 6)?;
        for (c, w) in [12, 48, 34, 32, 26, 18, 18].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        a.set_landscape();
        if let Some(d) = self.mudou_depois() {
            paragrafo(a, 3, 6, 180, &self.aviso_mudou("Esta aba", d), &e.aviso)?;
        }
        for (c, t) in ["Data", "Descrição", "Cliente ou fornecedor", "Categoria", "Linha da DRE", "Receita", "Despesa"].into_iter().enumerate() {
            a.write_string_with_format(4, c as u16, t, if c > 4 { &e.cab_num } else { &e.cab })?;
        }
        let mut l = 5u32;
        let (mut receita, mut despesa) = (0i64, 0i64);
        for x in &self.base.lancamentos {
            let partes: Vec<u16> = x.data_competencia.get(0..10).unwrap_or("").split('-').filter_map(|p| p.parse().ok()).collect();
            match partes.as_slice() {
                [ano, mes, dia] if ExcelDateTime::from_ymd(*ano, *mes as u8, *dia as u8).is_ok() => {
                    a.write_datetime_with_format(l, 0, ExcelDateTime::from_ymd(*ano, *mes as u8, *dia as u8)?, &e.data)?;
                }
                _ => texto(a, l, 0, &x.data_competencia, &e.texto)?,
            }
            texto(a, l, 1, x.descricao.as_deref().unwrap_or("—"), &e.texto)?;
            texto(a, l, 2, x.contraparte.as_deref().unwrap_or("—"), &e.texto)?;
            texto(a, l, 3, x.categoria.as_deref().unwrap_or("Sem categoria"), &e.texto)?;
            texto(a, l, 4, &crate::recibo::rotulo(&x.linha).unwrap_or_else(|| x.linha.clone()), &e.suave)?;
            let centavos = (x.valor * 100.0).round() as i64;
            let col = if x.tipo == "receita" { receita += centavos; 5 } else { despesa += centavos; 6 };
            a.write_number_with_format(l, col, centavos as f64 / 100.0, &e.dinheiro)?;
            a.write_blank(l, if col == 5 { 6 } else { 5 }, &e.dinheiro)?;
            l += 1;
        }
        let n = self.base.lancamentos.len();
        if n > 0 {
            a.autofilter(4, 0, l - 1, 6)?;
        } else {
            texto(a, l, 0, "Nenhum lançamento no mês.", &e.sub)?;
            l += 1;
        }
        let (r, d) = (receita as f64 / 100.0, despesa as f64 / 100.0);
        texto(a, l, 0, "Total", &e.total)?;
        texto(a, l, 1, &qtd(n as i64, "lançamento", "lançamentos"), &e.total)?;
        for c in 2..=4 {
            a.write_blank(l, c, &e.total)?;
        }
        formula(a, l, 5, &format!("=ROUND(SUM(F6:F{l}),2)"), r, &e.total_dinheiro)?;
        formula(a, l, 6, &format!("=ROUND(SUM(G6:G{l}),2)"), d, &e.total_dinheiro)?;
        let t = l + 1; // linha do total, contada a partir de 1
        let resultado = arred2(r - d);
        for (i, (rotulo, conta, valor)) in [
            ("Resultado (receitas menos despesas)", format!("=ROUND(F{t}-G{t},2)"), resultado),
            ("Resultado na DRE", format!("=DRE!C{linha_resultado}"), self.metricas.resultado),
            ("Diferença", format!("=ROUND(G{}-G{},2)", t + 1, t + 2), arred2(resultado - self.metricas.resultado)),
        ]
        .into_iter()
        .enumerate()
        {
            let k = l + 1 + i as u32;
            for c in 0..=5 {
                a.write_blank(k, c, &e.texto)?;
            }
            texto(a, k, 1, rotulo, &e.texto)?;
            formula(a, k, 6, &conta, valor, &e.dinheiro)?;
        }
        a.set_repeat_rows(0, 4)?;
        texto(a, l + 5, 0, "Mesma base da DRE: sem lançamentos cancelados e sem o que não é operacional (transferências, aportes).", &e.sub)?;
        a.set_freeze_panes(5, 0)?;
        Ok(())
    }

    fn aba_resumo(&self, a: &mut Worksheet, e: &Estilos, linha_resultado: u32) -> Feito {
        let (m, x) = (&self.metricas, &self.explicacao);
        const LARGURA: usize = 108;
        self.cabecalho(a, e, "Resumo", 2)?;
        for (c, w) in [40, 22, 50].into_iter().enumerate() {
            a.set_column_width(c as u16, w)?;
        }
        let anterior = mes_longo(&competencia_anterior(&m.competencia).unwrap_or_default());
        a.write_string_with_format(4, 0, "Números do mês", &e.cab)?;
        a.write_string_with_format(4, 1, mes_curto(&m.competencia), &e.cab_num)?;
        a.write_string_with_format(4, 2, "Como ler", &e.cab_recuo)?;
        let titulos = |v: &crate::metricas::Vencido| qtd(v.qtd, "título", "títulos");
        // (rótulo, valor, fórmula, nota); as linhas começam na 6 da planilha
        let numeros: [(&str, f64, Option<String>, String); 9] = [
            ("Receita", m.receita, None, "Tudo o que entrou como receita na DRE".into()),
            ("Despesa", m.despesa, None, "Custos, deduções e despesas da DRE".into()),
            (if m.resultado < 0.0 { "Resultado (prejuízo)" } else { "Resultado (lucro)" }, m.resultado, Some(format!("=DRE!C{linha_resultado}")), "Receita menos despesa; a conta está na aba DRE".into()),
            ("Margem", m.margem, Some("=IF(ABS(B6)<0.005,0,ROUND(B8/B6,6))".into()), "Resultado dividido pela receita".into()),
            ("Entradas no caixa", m.caixa.entradas, None, "Recebido no mês, sem transferência entre contas da empresa".into()),
            ("Saídas do caixa", m.caixa.saidas, None, "Pago no mês, sem transferência entre contas da empresa".into()),
            ("Saldo de caixa do mês", m.caixa.saldo, Some("=ROUND(B10-B11,2)".into()), "Entradas menos saídas".into()),
            ("A receber vencido", m.a_receber_vencido.valor, None, titulos(&m.a_receber_vencido)),
            ("A pagar vencido", m.a_pagar_vencido.valor, None, titulos(&m.a_pagar_vencido)),
        ];
        let total_recuo = e.total.clone().set_align(FormatAlign::Left).set_indent(1);
        let margem = e.dinheiro.clone().set_num_format("0.0%");
        for (i, (rotulo, valor, conta, nota)) in numeros.iter().enumerate() {
            let l = 5 + i as u32;
            let destaque = i == 2;
            let f = if destaque { &e.total_dinheiro } else if i == 3 { &margem } else { &e.dinheiro };
            a.write_string_with_format(l, 0, *rotulo, if destaque { &e.total } else { &e.texto })?;
            match conta {
                Some(c) => formula(a, l, 1, c, *valor, f)?,
                None => {
                    a.write_number_with_format(l, 1, *valor, f)?;
                }
            }
            a.write_string_with_format(l, 2, nota, if destaque { &total_recuo } else { &e.recuo })?;
        }
        let mut l = 15u32;
        let mut bloco = |titulo: &str, itens: Vec<String>| -> Feito {
            if itens.is_empty() {
                return Ok(());
            }
            a.write_string_with_format(l, 0, titulo, &e.secao)?;
            l += 1;
            for t in itens {
                paragrafo(a, l, 2, LARGURA, &t, &e.paragrafo)?;
                l += 1;
            }
            l += 1;
            Ok(())
        };
        bloco("O que aconteceu", x.resumo_executivo.split("\n\n").map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect())?;
        bloco(&format!("O que mudou em relação a {anterior}"), self.mudou_depois().map(|d| self.aviso_mudou("Este trecho", d)).into_iter().chain([self.base.por_que.resumo.clone()]).collect())?;
        bloco("Destaques", x.destaques.iter().map(|d| format!("{}: {}", d.titulo, d.explicacao)).collect())?;
        bloco(
            "Pontos de atenção",
            x.alertas
                .iter()
                .map(|v| {
                    let s = match v.severidade {
                        Severidade::Alta => "Alta",
                        Severidade::Media => "Média",
                        Severidade::Baixa => "Baixa",
                    };
                    let acao = if v.acao_sugerida.trim().is_empty() { String::new() } else { format!(" Ação sugerida: {}", v.acao_sugerida) };
                    format!("{s} · {}: {}{acao}", v.titulo, v.detalhe)
                })
                .collect(),
        )?;
        bloco("Perguntas para o cliente", x.perguntas_para_o_cliente.iter().enumerate().map(|(i, t)| format!("{}. {t}", i + 1)).collect())?;
        bloco("Pendências", x.pendencias.clone())?;
        Ok(())
    }

    /// O arquivo .xlsx, pronto para baixar.
    pub fn xlsx(&self) -> Result<Vec<u8>, XlsxError> {
        if self.base.lancamentos.len() > MAX_LANCAMENTOS {
            return Err(XlsxError::ParameterError(format!("mais de {MAX_LANCAMENTOS} lançamentos no mês: não cabem numa planilha do Excel")));
        }
        // um logo que a biblioteca não leia não pode impedir o relatório: sai com o nome
        let logo = self.logo.as_deref().and_then(|b| Image::new_from_buffer(b).ok()).map(|i| {
            i.set_scale_to_size(LOGO.0, LOGO.1, true).set_alt_text(limpo(&format!("Logo de {}", self.escritorio)))
        });
        let e = Estilos::novo(logo);
        let (mut resumo, mut dre, mut mudou, mut lanc) = (Worksheet::new(), Worksheet::new(), Worksheet::new(), Worksheet::new());
        resumo.set_name("Resumo")?;
        dre.set_name("DRE")?;
        mudou.set_name("O que mudou")?;
        lanc.set_name("Lançamentos")?;
        let linha_resultado = self.aba_dre(&mut dre, &e)?;
        self.aba_resumo(&mut resumo, &e, linha_resultado)?;
        self.aba_mudou(&mut mudou, &e)?;
        self.aba_lancamentos(&mut lanc, &e, linha_resultado)?;
        let mut abas = vec![resumo, dre];
        if let Some(p) = &self.pacote {
            let mut refs = pacote::Refs::default();
            let mut novas: Vec<Worksheet> = Vec::new();
            for nome in ["Como ler", "Impostos", "Conciliação", "Ajustes", "Pendências", "Checklist", "Obrigações"] {
                let mut a = Worksheet::new();
                a.set_name(nome)?;
                novas.push(a);
            }
            refs.das = self.aba_impostos(&mut novas[1], &e, p)?;
            self.aba_conciliacao(&mut novas[2], &e, p, &mut refs)?;
            self.aba_ajustes(&mut novas[3], &e, p, linha_resultado, &mut refs)?;
            self.aba_pendencias(&mut novas[4], &e, p, &mut refs)?;
            self.aba_checklist(&mut novas[5], &e, p, &mut refs)?;
            self.aba_obrigacoes(&mut novas[6], &e, p, &mut refs)?;
            self.aba_como_ler(&mut novas[0], &e, linha_resultado, &refs)?;
            let mut novas = novas.into_iter();
            let como_ler = novas.next().expect("sete abas");
            abas.insert(0, como_ler);
            abas.extend(novas);
        }
        abas.push(mudou);
        abas.push(lanc);
        let mut livro = Workbook::new();
        livro.set_properties(
            &DocProperties::new()
                .set_title(limpo(&format!("Fechamento de {} · {}", mes_longo(&self.metricas.competencia), self.cliente)))
                .set_author(limpo(&self.escritorio))
                .set_status(if self.previa() { PREVIA } else { "Revisado" }),
        );
        for aba in abas {
            livro.push_worksheet(aba);
        }
        livro.save_to_buffer()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
    use std::io::Cursor;

    const ABAS: [&str; 4] = ["Resumo", "DRE", "O que mudou", "Lançamentos"];

    async fn relatorio(pool: &SqlitePool, id: i64, comp: &str, revisado: bool) -> Relatorio {
        Relatorio {
            escritorio: "Contabilidade & Filhos".into(),
            logo: None,
            cliente: "=1+1 Padaria".into(),
            cnpj: None,
            revisado: revisado.then(|| ("Ana".into(), "2026-12-05 14:32:10".into())),
            metricas: crate::metricas::fechamento(pool, id, comp).await.unwrap(),
            explicacao: Explicacao { resumo_executivo: "=SOMA(1)".into(), destaques: vec![], alertas: vec![], perguntas_para_o_cliente: vec!["Qual foi o PIX?".into()], pendencias: vec![] },
            base: base(pool, id, comp).await.unwrap().unwrap(),
            pacote: None,
        }
    }

    fn abrir(b: Vec<u8>) -> Xlsx<Cursor<Vec<u8>>> {
        open_workbook_from_rs(Cursor::new(b)).unwrap()
    }

    /// (valor, fórmula) da célula na linha cujo rótulo (coluna `cr`) é `rotulo`.
    fn celula(l: &mut Xlsx<Cursor<Vec<u8>>>, aba: &str, cr: u32, rotulo: &str, col: u32) -> (f64, String) {
        let v = l.worksheet_range(aba).unwrap();
        let f = l.worksheet_formula(aba).unwrap();
        let linha = (0..=v.end().unwrap().0).find(|i| matches!(v.get_value((*i, cr)), Some(Data::String(s)) if s == rotulo)).unwrap_or_else(|| panic!("{aba}: sem {rotulo}"));
        let Some(Data::Float(n)) = v.get_value((linha, col)) else { panic!("{aba} {rotulo}: {:?}", v.get_value((linha, col))) };
        (*n, f.get_value((linha, col)).cloned().unwrap_or_default())
    }

    #[tokio::test]
    async fn planilha_bate_com_a_tela_e_texto_nao_vira_formula() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let clientes = crate::demo::carregar_demo(&pool, &cofre).await.unwrap();
        let perigo = "=HYPERLINK(\"http://x.com\",\"clique\")";
        let id = clientes[0].id;
        sqlx::query("UPDATE lancamentos SET descricao = ? WHERE id = (SELECT MIN(id) FROM lancamentos WHERE cliente_id = ? AND data_competencia LIKE '2026-11%' AND status <> 'cancelado')")
            .bind(perigo)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        // estorno: receita lançada numa conta de despesa, nos dois meses
        for comp in ["2026-10", "2026-11"] {
            sqlx::query(
                "UPDATE lancamentos SET tipo = 'receita' WHERE id = (SELECT MIN(l.id) FROM lancamentos l JOIN categorias c ON c.id = l.categoria_id
                 WHERE l.cliente_id = ? AND l.data_competencia LIKE ? AND l.status <> 'cancelado' AND c.grupo_dre = 'despesas_operacionais')",
            )
            .bind(id)
            .bind(format!("{comp}%"))
            .execute(&pool)
            .await
            .unwrap();
        }
        for (i, c) in clientes.iter().enumerate() {
            for revisado in [false, true] {
                let r = relatorio(&pool, c.id, "2026-11", revisado).await;
                let mut l = abrir(r.xlsx().unwrap());
                assert_eq!(l.sheet_names(), ABAS);
                for aba in ABAS {
                    let faixa = l.worksheet_range(aba).unwrap();
                    let previa = faixa.used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s == PREVIA));
                    assert_eq!(previa, !revisado, "{aba}: só o mês não aprovado sai como prévia");
                    // só contas nossas viram fórmula
                    for (_, _, f) in l.worksheet_formula(aba).unwrap().used_cells().filter(|(_, _, f)| !f.is_empty()) {
                        assert!(!f.contains("HYPERLINK") && !f.contains("SOMA") && !f.contains("1+1"), "{aba}: {f}");
                    }
                }
                // cada linha da DRE igual à da tela
                for d in &r.metricas.dre {
                    assert_eq!(celula(&mut l, "DRE", 0, &d.rotulo, 2).0, d.valor);
                    assert_eq!(celula(&mut l, "DRE", 0, &d.rotulo, 3).0, d.anterior);
                }
                let (v, f) = celula(&mut l, "DRE", 0, "Resultado", 2);
                assert_eq!(v, r.metricas.resultado);
                assert!(f.contains("SUMIF"), "{f}");
                assert_eq!(celula(&mut l, "DRE", 0, "Resultado", 3).0, r.base.por_que.resultado_anterior);
                // o estorno já abate a própria conta: a DRE fecha sem linha de ajuste
                assert!(!l.worksheet_range("DRE").unwrap().used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s.starts_with("Estornos"))));
                // refaz a conta da fórmula com as células do arquivo
                let dre = l.worksheet_range("DRE").unwrap();
                for (col, esperado) in [(2, r.metricas.resultado), (3, r.base.por_que.resultado_anterior)] {
                    let soma: f64 = (5..=dre.end().unwrap().0)
                        .map(|i| match (dre.get_value((i, 1)), dre.get_value((i, col))) {
                            (Some(Data::String(s)), Some(Data::Float(v))) if s == "soma" => *v,
                            (Some(Data::String(s)), Some(Data::Float(v))) if s == "subtrai" => -v,
                            _ => 0.0,
                        })
                        .sum();
                    assert_eq!(arred2(soma), esperado, "{} col {col}", c.nome);
                }
                // causas e lançamentos fecham no mesmo resultado
                let (v, f) = celula(&mut l, "O que mudou", 0, "Resultado de novembro de 2026", 1);
                assert_eq!(v, r.metricas.resultado);
                assert!(f.contains("SUM(B7"), "{f}");
                assert_eq!(celula(&mut l, "Lançamentos", 0, "Total", 5).0, r.metricas.receita);
                assert_eq!(celula(&mut l, "Lançamentos", 0, "Total", 6).0, r.metricas.despesa);
                assert_eq!(celula(&mut l, "Lançamentos", 1, "Diferença", 6).0, 0.0);
                assert_eq!(celula(&mut l, "Resumo", 0, "Saldo de caixa do mês", 1).0, r.metricas.caixa.saldo);
                if i == 0 {
                    let lanc = l.worksheet_range("Lançamentos").unwrap();
                    assert!(lanc.used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s == perigo)), "a descrição fica como texto");
                    assert_eq!(dre.get_value((0, 0)), Some(&Data::String("DRE · =1+1 Padaria".into())));
                    assert!(l.worksheet_range("Resumo").unwrap().used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s == "=SOMA(1)")));
                }
            }
        }
    }

    #[tokio::test]
    async fn lancamento_novo_depois_da_aprovacao_aparece_como_diferenca() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let id = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let mut r = relatorio(&pool, id, "2026-11", true).await;
        r.metricas.resultado = arred2(r.metricas.resultado - 100.0);
        let mut l = abrir(r.xlsx().unwrap());
        assert_eq!(celula(&mut l, "Lançamentos", 1, "Diferença", 6).0, 100.0);
        for aba in ["Resumo", "O que mudou", "Lançamentos"] {
            let faixa = l.worksheet_range(aba).unwrap();
            assert!(faixa.used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s.contains("mudaram depois") && s.contains("R$ 100,00"))), "{aba}");
        }
    }

    /// Média 4 da P8: trocar o grupo de uma conta não muda o resultado, mas muda as linhas aprovadas.
    #[tokio::test]
    async fn conta_que_trocou_de_linha_depois_da_aprovacao_avisa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let id = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let avisa = |r: &Relatorio| {
            let mut l = abrir(r.xlsx().unwrap());
            ["Resumo", "O que mudou", "Lançamentos"].map(|aba| l.worksheet_range(aba).unwrap().used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s.contains("mudaram depois") && s.contains("o mesmo"))))
        };
        let mut r = relatorio(&pool, id, "2026-11", true).await;
        assert_eq!(avisa(&r), [false; 3], "nada mudou");
        sqlx::query("UPDATE categorias SET grupo_dre = 'custos' WHERE cliente_id = ? AND nome = 'Aluguel'").bind(id).execute(&pool).await.unwrap();
        r.base = base(&pool, id, "2026-11").await.unwrap().unwrap();
        assert_eq!(r.metricas.resultado, r.base.por_que.resultado_atual);
        assert_eq!(avisa(&r), [true; 3]);
    }

    /// Mês aprovado quando a linha ainda somava o estorno: nada mudou na base, então não avisa.
    #[tokio::test]
    async fn mes_aprovado_antes_de_o_estorno_abater_nao_avisa_a_toa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let id = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        sqlx::query(
            "INSERT INTO lancamentos (cliente_id, fonte_id, id_externo, tipo, categoria_id, descricao, data_competencia, valor, status)
             SELECT cliente_id, fonte_id, 'devolucao', 'despesa', categoria_id, 'Devolução', '2026-11-20', 100, 'aberto' FROM lancamentos
             WHERE cliente_id = ? AND categoria_id IN (SELECT id FROM categorias WHERE grupo_dre = 'receita_bruta') LIMIT 1",
        )
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
        let mut r = relatorio(&pool, id, "2026-11", true).await;
        // como era gravado: venda + devolução
        r.metricas.dre.iter_mut().find(|d| d.grupo == "receita_bruta").unwrap().valor += 200.0;
        let mut l = abrir(r.xlsx().unwrap());
        for aba in ["Resumo", "O que mudou", "Lançamentos"] {
            assert!(!l.worksheet_range(aba).unwrap().used_cells().any(|(_, _, d)| matches!(d, Data::String(s) if s.contains("mudaram depois que"))), "{aba}");
        }
    }

    #[tokio::test]
    async fn logo_em_todas_as_abas_sem_mudar_as_linhas_nem_a_previa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let id = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        let mut r = relatorio(&pool, id, "2026-11", false).await;
        let sem = r.xlsx().unwrap();
        let png = crate::marca::testes::png(900, 300);
        r.logo = Some(png.clone());
        let com = r.xlsx().unwrap();
        for aba in ABAS {
            let (a, b) = (abrir(sem.clone()).worksheet_range(aba).unwrap(), abrir(com.clone()).worksheet_range(aba).unwrap());
            assert_eq!(a, b, "{aba}: o logo não muda nenhuma célula");
            assert_eq!(b.get_value((1, 0)), Some(&Data::String("Preparado por Contabilidade & Filhos · Fechamento de novembro de 2026".into())));
            assert_eq!(b.get_value((2, 0)), Some(&Data::String(PREVIA.into())));
        }
        let mut z = zip::ZipArchive::new(Cursor::new(com)).unwrap();
        let mut bytes = vec![];
        std::io::Read::read_to_end(&mut z.by_name("xl/media/image1.png").unwrap(), &mut bytes).unwrap();
        assert_eq!(bytes, png);
        assert_eq!(z.file_names().filter(|n| n.as_ref().is_ok_and(|n| n.starts_with("xl/drawings/drawing"))).count(), 4);
        assert_eq!(z.file_names().filter(|n| n.as_ref().is_ok_and(|n| n.starts_with("xl/media/"))).count(), 1, "um arquivo só, usado nas quatro abas");
        // logo ilegível: o relatório sai mesmo assim
        r.logo = Some(vec![0; 40]);
        assert!(r.xlsx().is_ok());
    }

    #[test]
    fn nome_do_arquivo_so_com_letras_simples() {
        assert_eq!(nome_arquivo("Padaria Pão \"Dourado\" & Cia/\r\n", "2026-11", true), "fechamento-padaria-pao-dourado-cia-2026-11-previa.xlsx");
        assert_eq!(nome_arquivo("日本", "2026-11", false), "fechamento-cliente-2026-11.xlsx");
    }
}
