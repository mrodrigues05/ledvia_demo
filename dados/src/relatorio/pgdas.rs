//! Excel e PDF da memória do PGDAS-D e do rascunho da DEFIS (demanda L6), com os mesmos estilos
//! do pacote de revisão. Nenhum número é feito aqui: vêm de `motor::pgdas`. Os totais vão como
//! fórmula, com o valor do motor gravado junto.

use motor::simples::TRIBUTOS;
use rust_xlsxwriter::utility::row_col_to_cell;

use super::guia::{ATENCAO, ATENCAO_FUNDO, Doc, LARG, LIGACAO, LIMA, MARGEM, TEXTO, TEXTO_2, quebrar};
use super::*;
use crate::pgdas::{Cabecalho, DocumentoDefis, DocumentoMemoria};

/// `memoria-pgdas-padaria-pao-dourado-2026-11-previa.xlsx`, no padrão do Excel do fechamento.
pub fn nome_documento(prefixo: &str, cliente: &str, periodo: &str, previa: bool, ext: &str) -> String {
    let x = nome_arquivo(cliente, periodo, previa);
    let resto = x.trim_start_matches("fechamento-").trim_end_matches(".xlsx");
    format!("{prefixo}-{resto}.{ext}")
}

fn reais(c: i64) -> String {
    formatar_reais(c as f64 / 100.0)
}

fn cab(a: &mut Worksheet, e: &Estilos, titulo: &str, c: &Cabecalho, periodo: &str, ultima: u16) -> Feito {
    texto(a, 0, 0, &format!("{titulo} · {}", c.cliente), &e.titulo)?;
    a.set_row_height(0, 24)?;
    let cnpj = c.cnpj.as_deref().filter(|x| !x.trim().is_empty()).map(|x| format!(" · CNPJ {}", crate::util::formatar_documento(x))).unwrap_or_default();
    texto(a, 1, 0, &format!("Preparado por {} · {periodo}{cnpj}", c.escritorio), &e.sub)?;
    match &c.aprovado {
        Some((por, em)) => texto(a, 2, 0, &format!("Aprovado por {por} em {}", data_hora(em)), &e.revisado)?,
        None => {
            for col in 1..=ultima {
                a.write_blank(2, col, &e.previa)?;
            }
            texto(a, 2, 0, PREVIA, &e.previa)?;
        }
    }
    a.set_repeat_rows(0, 2)?;
    a.set_paper_size(9).set_print_fit_to_pages(1, 0).set_margins(0.5, 0.5, 0.6, 0.7, 0.3, 0.3);
    a.set_footer(if c.previa { format!("&L{PREVIA}&R&P/&N") } else { "&R&P/&N".to_string() });
    a.set_screen_gridlines(false);
    Ok(())
}

fn cabecalhos(a: &mut Worksheet, e: &Estilos, l: u32, nomes: &[(&str, f64, bool)]) -> Feito {
    for (i, (n, largura, numero)) in nomes.iter().enumerate() {
        a.set_column_width(i as u16, *largura)?;
        texto(a, l, i as u16, n, if *numero { &e.cab_num } else { &e.cab })?;
    }
    Ok(())
}

fn lista(a: &mut Worksheet, e: &Estilos, mut l: u32, titulo: &str, itens: &[String]) -> Result<u32, XlsxError> {
    if itens.is_empty() {
        return Ok(l);
    }
    texto(a, l, 0, titulo, &e.secao)?;
    l += 1;
    for t in itens {
        paragrafo(a, l, 1, 110, &format!("• {t}"), &e.paragrafo)?;
        l += 1;
    }
    Ok(l + 1)
}

/// Caixa de prévia (ou a linha de aprovação) do PDF.
fn situacao_pdf(d: &mut Doc, c: &Cabecalho, porque: &str) {
    let util = LARG - 2.0 * MARGEM;
    match &c.aprovado {
        None => {
            let linhas = quebrar(&d.fontes[0], porque, 10.0, util - 24.0);
            let h = 30.0 + linhas.len() as f32 * 14.0;
            let topo = d.y;
            d.caixa(MARGEM, topo - h, util, h, ATENCAO_FUNDO);
            d.escrever(MARGEM + 12.0, topo - 20.0, 12.0, true, ATENCAO, "PRÉVIA · ainda não revisada pelo contador");
            for (i, l) in linhas.iter().enumerate() {
                d.escrever(MARGEM + 12.0, topo - 36.0 - i as f32 * 14.0, 10.0, false, ATENCAO, l);
            }
            d.y = topo - h;
        }
        Some((por, em)) => d.paragrafo(MARGEM, util, 12.0, true, LIGACAO, &format!("Aprovado por {por} em {}", data_hora(em))),
    }
}

fn capa(d: &mut Doc, c: &Cabecalho, titulo: &str, periodo: &str) {
    let util = LARG - 2.0 * MARGEM;
    d.y -= 6.0;
    let y = d.y;
    d.escrever(MARGEM, y, 10.0, false, TEXTO_2, &format!("Preparado por {}", c.escritorio));
    d.y -= 34.0;
    let y = d.y;
    d.caixa(MARGEM, y - 4.0, 4.0, 26.0, LIMA);
    d.escrever(MARGEM + 12.0, y, 22.0, true, TEXTO, titulo);
    d.y -= 8.0;
    d.paragrafo(MARGEM, util, 15.0, true, TEXTO, &c.cliente);
    let cnpj = c.cnpj.as_deref().filter(|x| !x.trim().is_empty()).map(|x| format!(" · CNPJ {}", crate::util::formatar_documento(x))).unwrap_or_default();
    d.paragrafo(MARGEM, util, 11.0, false, TEXTO_2, &format!("{periodo}{cnpj}"));
    d.y -= 14.0;
}

/// Rótulo à esquerda, valor à direita e a conta embaixo, em letra menor.
fn linha_valor(d: &mut Doc, rotulo: &str, valor: &str, destaque: bool, conta: &str) {
    let util = LARG - 2.0 * MARGEM;
    let linhas = quebrar(&d.fontes[destaque as usize], rotulo, 10.0, util - 130.0);
    d.caber(15.0 * linhas.len() as f32 + 22.0);
    for (i, l) in linhas.iter().enumerate() {
        d.y -= 14.5;
        let y = d.y;
        d.escrever(MARGEM, y, 10.0, destaque, TEXTO, l);
        if i == 0 {
            d.direita(LARG - MARGEM, y, 10.0, true, if valor.starts_with("Preencher") { ATENCAO } else { TEXTO }, valor);
        }
    }
    if !conta.is_empty() {
        d.paragrafo(MARGEM + 10.0, util - 10.0, 8.0, false, TEXTO_2, conta);
    }
    d.y -= 5.0;
    let y = d.y;
    d.fio(y);
}

impl DocumentoMemoria {
    fn periodo(&self) -> String {
        format!("PGDAS-D de {}", mes_longo(&self.memoria.competencia))
    }

    pub fn nome(&self, ext: &str) -> String {
        nome_documento("memoria-pgdas", &self.cabecalho.cliente, &self.memoria.competencia, self.cabecalho.previa, ext)
    }

    /// Campos, Atividades, Meses e O que falta.
    pub fn xlsx(&self) -> Result<Vec<u8>, XlsxError> {
        let (m, c) = (&self.memoria, &self.cabecalho);
        let e = Estilos::novo(None);
        let mut wb = Workbook::new();
        wb.set_properties(&DocProperties::new().set_title(self.periodo()).set_author(&c.escritorio).set_comment("Números calculados pelo motor da Ledvia"));

        let a = wb.add_worksheet().set_name("Campos")?;
        cab(a, &e, "Memória do PGDAS-D", c, &self.periodo(), 4)?;
        cabecalhos(a, &e, 4, &[("Grupo", 30.0, false), ("Campo", 52.0, false), ("Valor", 18.0, true), ("Conta", 80.0, false), ("De onde vem", 34.0, false)])?;
        let (mut tributos_de, mut tributos_ate) = (None::<u32>, 0u32);
        for (l, x) in (5u32..).zip(m.campos.iter()) {
            texto(a, l, 0, &x.grupo, &e.suave)?;
            texto(a, l, 1, &x.campo, &e.texto)?;
            let total = x.campo == "Total do DAS";
            match (x.centavos, &x.texto) {
                (Some(v), _) if total && tributos_de.is_some() => {
                    let conta = format!("SUM({}:{})", row_col_to_cell(tributos_de.unwrap_or(l), 2), row_col_to_cell(tributos_ate, 2));
                    formula(a, l, 2, &conta, v as f64 / 100.0, &e.total_dinheiro)?;
                }
                (Some(v), _) => {
                    a.write_number_with_format(l, 2, v as f64 / 100.0, &e.dinheiro)?;
                    if x.grupo.starts_with("4.") {
                        tributos_de.get_or_insert(l);
                        tributos_ate = l;
                    }
                }
                (None, Some(t)) => texto(a, l, 2, t, &e.traco)?,
                (None, None) => texto(a, l, 2, "—", &e.traco)?,
            }
            texto(a, l, 3, &x.conta, &e.suave)?;
            texto(a, l, 4, &x.origem, &e.suave)?;
        }

        let a = wb.add_worksheet().set_name("Atividades")?;
        let mut cols: Vec<(&str, f64, bool)> = vec![("Atividade no PGDAS-D", 46.0, false), ("Marcações", 46.0, false), ("Anexo", 8.0, false), ("Receita", 16.0, true), ("Alíquota efetiva", 12.0, true)];
        cols.extend(TRIBUTOS.iter().map(|t| (*t, 13.0, true)));
        cols.push(("DAS", 16.0, true));
        let ultima = cols.len() as u16 - 1;
        cab(a, &e, "Memória do PGDAS-D", c, &self.periodo(), ultima)?;
        cabecalhos(a, &e, 4, &cols)?;
        let pct = Format::new().set_num_format("0.0000%").set_border_bottom(FormatBorder::Hair).set_border_bottom_color("#C3D2CA");
        let mut l = 5u32;
        for at in &m.atividades {
            texto(a, l, 0, &at.descricao, &e.texto)?;
            texto(a, l, 1, &at.marcacoes.join("; "), &e.suave)?;
            texto(a, l, 2, &at.anexo, &e.texto)?;
            a.write_number_with_format(l, 3, at.receita_centavos as f64 / 100.0, &e.dinheiro)?;
            a.write_number_with_format(l, 4, at.aliquota_efetiva, &pct)?;
            for (i, nome) in TRIBUTOS.iter().enumerate() {
                let col = 5 + i as u16;
                match at.tributos.iter().find(|t| t.tributo == *nome) {
                    Some(t) if t.fora => texto(a, l, col, "já recolhido", &e.traco)?,
                    Some(t) => {
                        a.write_number_with_format(l, col, t.centavos as f64 / 100.0, &e.dinheiro)?;
                    }
                    None => texto(a, l, col, "—", &e.traco)?,
                }
            }
            let soma = format!("SUM({}:{})", row_col_to_cell(l, 5), row_col_to_cell(l, ultima - 1));
            formula(a, l, ultima, &soma, at.das_centavos as f64 / 100.0, &e.dinheiro)?;
            l += 1;
        }
        texto(a, l, 0, "Total", &e.total)?;
        for col in 1..=ultima {
            if col == 3 || col >= 5 {
                let soma = format!("SUM({}:{})", row_col_to_cell(5, col), row_col_to_cell(l - 1, col));
                let valor = match col {
                    3 => m.atividades.iter().map(|x| x.receita_centavos).sum::<i64>(),
                    c if c == ultima => m.das_centavos,
                    c => m.por_tributo.iter().find(|t| t.tributo == TRIBUTOS[c as usize - 5]).map_or(0, |t| t.centavos),
                };
                formula(a, l, col, &soma, valor as f64 / 100.0, &e.total_dinheiro)?;
            } else {
                a.write_blank(l, col, &e.total)?;
            }
        }

        let a = wb.add_worksheet().set_name("Meses")?;
        let folha = m.fator_r.is_some();
        cab(a, &e, "Memória do PGDAS-D", c, &self.periodo(), if folha { 4 } else { 3 })?;
        let mut cols = vec![("Mês", 14.0, false), ("Vendas", 18.0, true), ("Devoluções", 18.0, true), ("Receita (RBT12)", 18.0, true)];
        if folha {
            cols.push(("Folha (fator R)", 18.0, true));
        }
        cabecalhos(a, &e, 4, &cols)?;
        let mut l = 5u32;
        for x in &m.meses {
            texto(a, l, 0, &mes_curto(&x.mes), &e.texto)?;
            a.write_number_with_format(l, 1, x.vendas_centavos as f64 / 100.0, &e.dinheiro)?;
            a.write_number_with_format(l, 2, x.devolucoes_centavos as f64 / 100.0, &e.dinheiro)?;
            formula(a, l, 3, &format!("{}-{}", row_col_to_cell(l, 1), row_col_to_cell(l, 2)), x.receita_centavos as f64 / 100.0, &e.dinheiro)?;
            if let Some(f) = x.folha_centavos {
                a.write_number_with_format(l, 4, f as f64 / 100.0, &e.dinheiro)?;
            }
            l += 1;
        }
        if !m.meses.is_empty() {
            texto(a, l, 0, "Soma", &e.total)?;
            let soma = |col: u16, v: i64, a: &mut Worksheet| formula(a, l, col, &format!("SUM({}:{})", row_col_to_cell(5, col), row_col_to_cell(l - 1, col)), v as f64 / 100.0, &e.total_dinheiro);
            soma(1, m.meses.iter().map(|x| x.vendas_centavos).sum(), a)?;
            soma(2, m.meses.iter().map(|x| x.devolucoes_centavos).sum(), a)?;
            soma(3, m.meses.iter().map(|x| x.receita_centavos).sum(), a)?;
            if folha {
                soma(4, m.meses.iter().filter_map(|x| x.folha_centavos).sum(), a)?;
            }
            l += 2;
            let nota = if m.meses_base == 12 || m.meses_base == 0 {
                format!("RBT12 do PGDAS-D: {}. A soma acima é a dos 12 meses.", reais(m.rbt12_centavos))
            } else {
                format!("RBT12 do PGDAS-D: {}. Início de atividade: média dos {} meses com receita × 12 (veja a conta na aba Campos).", reais(m.rbt12_centavos), m.meses_base)
            };
            paragrafo(a, l, 3, 90, &nota, &e.paragrafo)?;
        }

        let a = wb.add_worksheet().set_name("O que falta")?;
        cab(a, &e, "Memória do PGDAS-D", c, &self.periodo(), 1)?;
        a.set_column_width(0, 4)?;
        a.set_column_width(1, 120)?;
        let l = lista(a, &e, 4, "O que a Ledvia ainda não separa (preencher no escritório)", &m.nao_separa)?;
        let l = lista(a, &e, l, "A conferir", &m.a_conferir)?;
        lista(a, &e, l, "Avisos da conta", &m.avisos)?;
        wb.save_to_buffer()
    }

    pub fn pdf(&self) -> Vec<u8> {
        let (m, c) = (&self.memoria, &self.cabecalho);
        let util = LARG - 2.0 * MARGEM;
        let mut d = Doc::novo();
        capa(&mut d, c, "Memória do PGDAS-D", &format!("Competência {}", mes_longo(&m.competencia)));
        situacao_pdf(&mut d, c, "O mês ainda não foi aprovado: os valores podem mudar até o contador aprovar. Confira antes de transmitir.");
        let mut grupo = "";
        for x in &m.campos {
            if x.grupo != grupo {
                grupo = &x.grupo;
                d.titulo(grupo);
            }
            let valor = x.centavos.map(reais).or_else(|| x.texto.clone()).unwrap_or_else(|| "—".into());
            linha_valor(&mut d, &x.campo, &valor, x.campo == "Total do DAS", &x.conta);
        }
        d.titulo("Atividades e tributos");
        for at in &m.atividades {
            d.caber(60.0);
            d.y -= 6.0;
            d.paragrafo(MARGEM, util, 10.5, true, TEXTO, &format!("{} · Anexo {} · {}", at.descricao, at.anexo, reais(at.receita_centavos)));
            if !at.marcacoes.is_empty() {
                d.paragrafo(MARGEM, util, 9.0, false, TEXTO_2, &at.marcacoes.join("; "));
            }
            for t in &at.tributos {
                let v = if t.fora { "já recolhido antes".to_string() } else { reais(t.centavos) };
                linha_valor(&mut d, &t.tributo, &v, false, "");
            }
            linha_valor(&mut d, "DAS desta atividade", &reais(at.das_centavos), true, "");
        }
        for (titulo, itens) in [("O que a Ledvia ainda não separa", &m.nao_separa), ("A conferir", &m.a_conferir), ("Avisos da conta", &m.avisos)] {
            if itens.is_empty() {
                continue;
            }
            d.titulo(titulo);
            for t in itens {
                d.paragrafo(MARGEM, util, 9.5, false, TEXTO, &format!("• {t}"));
            }
        }
        d.terminar(&format!("Memória do PGDAS-D · {} · {}", c.cliente, mes_longo(&m.competencia)), &c.escritorio, c.previa)
    }
}

impl DocumentoDefis {
    fn periodo(&self) -> String {
        format!("DEFIS de {} (entrega até {})", self.defis.ano, dia(&self.defis.prazo))
    }

    pub fn nome(&self, ext: &str) -> String {
        nome_documento("rascunho-defis", &self.cabecalho.cliente, &self.defis.ano.to_string(), self.cabecalho.previa, ext)
    }

    fn valor(l: &motor::pgdas::LinhaDefis) -> String {
        l.centavos.map(reais).or_else(|| l.texto.clone()).unwrap_or_else(|| "Preencher no escritório".into())
    }

    pub fn xlsx(&self) -> Result<Vec<u8>, XlsxError> {
        let (f, c) = (&self.defis, &self.cabecalho);
        let e = Estilos::novo(None);
        let mut wb = Workbook::new();
        wb.set_properties(&DocProperties::new().set_title(self.periodo()).set_author(&c.escritorio).set_comment("Números calculados pelo motor da Ledvia"));
        let a = wb.add_worksheet().set_name("Quadros")?;
        cab(a, &e, "Rascunho da DEFIS", c, &self.periodo(), 4)?;
        cabecalhos(a, &e, 4, &[("Quadro", 30.0, false), ("Campo", 52.0, false), ("Valor", 22.0, true), ("Quem preenche", 18.0, false), ("Conta ou motivo", 90.0, false)])?;
        let mut l = 5u32;
        for q in &f.quadros {
            for x in &q.linhas {
                texto(a, l, 0, &q.titulo, &e.suave)?;
                texto(a, l, 1, &x.campo, &e.texto)?;
                match x.centavos {
                    Some(v) => {
                        a.write_number_with_format(l, 2, v as f64 / 100.0, &e.dinheiro)?;
                    }
                    None => texto(a, l, 2, &Self::valor(x), &e.traco)?,
                }
                texto(a, l, 3, if x.quem == "ledvia" { "Ledvia" } else { "Escritório" }, &e.texto)?;
                texto(a, l, 4, &x.conta, &e.suave)?;
                l += 1;
            }
        }
        l += 1;
        paragrafo(a, l, 4, 140, &f.prazo_regra, &e.paragrafo)?;
        lista(a, &e, l + 2, "Avisos", &f.avisos)?;

        let a = wb.add_worksheet().set_name("Meses")?;
        let cols = [
            ("Mês", 12.0, false),
            ("Receita", 16.0, true),
            ("Devoluções", 16.0, true),
            ("Folha", 16.0, true),
            ("DAS (memória)", 16.0, true),
            ("IRPJ no DAS", 16.0, true),
            ("Receita × presunção", 18.0, true),
            ("Exportação", 16.0, true),
            ("Mês aprovado", 12.0, false),
        ];
        cab(a, &e, "Rascunho da DEFIS", c, &self.periodo(), 8)?;
        cabecalhos(a, &e, 4, &cols)?;
        let mut l = 5u32;
        for x in &f.meses {
            texto(a, l, 0, &mes_curto(&x.mes), &e.texto)?;
            for (col, v) in [(1, Some(x.receita_centavos)), (2, Some(x.devolucoes_centavos)), (3, Some(x.folha_centavos)), (4, x.das_centavos), (5, Some(x.irpj_centavos)), (6, Some(x.presumido_centavos)), (7, Some(x.exportacao_centavos))] {
                match v {
                    Some(v) => {
                        a.write_number_with_format(l, col, v as f64 / 100.0, &e.dinheiro)?;
                    }
                    None => texto(a, l, col, "—", &e.traco)?,
                }
            }
            texto(a, l, 8, if x.aprovado { "Sim" } else { "Não (prévia)" }, &e.texto)?;
            l += 1;
        }
        texto(a, l, 0, "Ano", &e.total)?;
        let somas: [i64; 7] = [
            f.meses.iter().map(|x| x.receita_centavos).sum(),
            f.meses.iter().map(|x| x.devolucoes_centavos).sum(),
            f.meses.iter().map(|x| x.folha_centavos).sum(),
            f.meses.iter().filter_map(|x| x.das_centavos).sum(),
            f.meses.iter().map(|x| x.irpj_centavos).sum(),
            f.meses.iter().map(|x| x.presumido_centavos).sum(),
            f.meses.iter().map(|x| x.exportacao_centavos).sum(),
        ];
        for (i, v) in somas.iter().enumerate() {
            let col = i as u16 + 1;
            formula(a, l, col, &format!("SUM({}:{})", row_col_to_cell(5, col), row_col_to_cell(l - 1, col)), *v as f64 / 100.0, &e.total_dinheiro)?;
        }
        texto(a, l, 8, &format!("{} de 12", f.meses_aprovados), &e.total)?;
        wb.save_to_buffer()
    }

    pub fn pdf(&self) -> Vec<u8> {
        let (f, c) = (&self.defis, &self.cabecalho);
        let util = LARG - 2.0 * MARGEM;
        let mut d = Doc::novo();
        capa(&mut d, c, &format!("Rascunho da DEFIS {}", f.ano), &format!("Entrega até {}", dia(&f.prazo)));
        situacao_pdf(&mut d, c, &format!("{} dos 12 meses do ano estão aprovados: os valores podem mudar. Confira antes de transmitir.", f.meses_aprovados));
        d.y -= 6.0;
        d.paragrafo(MARGEM, util, 9.0, false, TEXTO_2, &f.prazo_regra);
        for q in &f.quadros {
            d.titulo(&q.titulo);
            for x in &q.linhas {
                linha_valor(&mut d, &x.campo, &Self::valor(x), false, &x.conta);
            }
        }
        d.titulo("Receita e DAS mês a mês");
        for x in &f.meses {
            let rotulo = format!("{}{}", mes_curto(&x.mes), if x.aprovado { "" } else { " (prévia)" });
            let das = x.das_centavos.map(reais).unwrap_or_else(|| "—".into());
            linha_valor(&mut d, &rotulo, &reais(x.receita_centavos), false, &format!("DAS {das} · IRPJ no DAS {}", reais(x.irpj_centavos)));
        }
        if !f.avisos.is_empty() {
            d.titulo("Avisos");
            for t in &f.avisos {
                d.paragrafo(MARGEM, util, 9.5, false, TEXTO, &format!("• {t}"));
            }
        }
        d.terminar(&format!("Rascunho da DEFIS {} · {}", f.ano, c.cliente), &c.escritorio, c.previa)
    }
}

fn dia(d: &str) -> String {
    match (d.get(0..4), d.get(5..7), d.get(8..10)) {
        (Some(a), Some(m), Some(x)) => format!("{x}/{m}/{a}"),
        _ => d.into(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn excel_e_pdf_da_memoria_e_da_defis_saem_com_previa() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let ids: Vec<i64> = crate::demo::carregar_demo(&pool, &cofre).await.unwrap().iter().map(|c| c.id).collect();
        let mut feitos = 0;
        for id in ids {
            let Ok(m) = crate::pgdas::memoria(&pool, id, "2026-11").await else { continue };
            let x = m.xlsx().unwrap();
            assert!(x.starts_with(b"PK"));
            let mut l = calamine::open_workbook_from_rs::<calamine::Xlsx<_>, _>(std::io::Cursor::new(x)).unwrap();
            use calamine::Reader;
            assert_eq!(l.sheet_names(), ["Campos", "Atividades", "Meses", "O que falta"]);
            let campos = l.worksheet_range("Campos").unwrap();
            assert_eq!(campos.get_value((2, 0)).map(|v| v.to_string()), Some(PREVIA.to_string()), "mês não aprovado é prévia");
            let pdf = m.pdf();
            assert!(pdf.starts_with(b"%PDF"));
            assert!(m.nome("pdf").starts_with("memoria-pgdas-") && m.nome("pdf").ends_with("-2026-11-previa.pdf"));
            let f = crate::pgdas::defis(&pool, id, 2026).await.unwrap();
            assert!(f.xlsx().unwrap().starts_with(b"PK"));
            assert!(f.pdf().starts_with(b"%PDF"));
            assert!(f.nome("xlsx").starts_with("rascunho-defis-") && f.nome("xlsx").ends_with("-2026-previa.xlsx"));
            feitos += 1;
        }
        assert!(feitos > 0);
    }
}
