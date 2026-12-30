//! PDF "Guia de leitura" do pacote de revisão: capa com a situação e o resumo em R$, o que
//! conferir em cada aba do Excel e os pontos de atenção do mês, com onde achar cada um.
//!
//! Gerado no servidor com `pdf-writer` e a fonte Geist embutida (licença OFL, em
//! `dados/fontes/geist`). Nenhum número é feito aqui: vêm das métricas gravadas e do pacote.

use pdf_writer::types::FontFlags;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use super::*;

const REGULAR: &[u8] = include_bytes!("../../fontes/geist/Geist-Regular.ttf");
const SEMI: &[u8] = include_bytes!("../../fontes/geist/Geist-SemiBold.ttf");

/// A frase que vai no rodapé de toda página.
pub const RODAPE: &str = "Números calculados pelo código; a IA só escreve o texto";

/// A4 em pontos e as margens.
pub(crate) const LARG: f32 = 595.0;
pub(crate) const ALT: f32 = 842.0;
pub(crate) const MARGEM: f32 = 56.0;
pub(crate) const TOPO: f32 = ALT - 64.0;
const BASE: f32 = 70.0;

pub(crate) type Cor = (f32, f32, f32);
const fn cor(hex: u32) -> Cor {
    (((hex >> 16) & 0xFF) as f32 / 255.0, ((hex >> 8) & 0xFF) as f32 / 255.0, (hex & 0xFF) as f32 / 255.0)
}
pub(crate) const TEXTO: Cor = cor(0x0C0A08);
pub(crate) const TEXTO_2: Cor = cor(0x47423B);
pub(crate) const LIGACAO: Cor = cor(0x2F6A12);
pub(crate) const LIMA: Cor = cor(0xB8F26A);
pub(crate) const BORDA: Cor = cor(0xE7E4DE);
pub(crate) const ATENCAO: Cor = cor(0x8A5A00);
pub(crate) const ATENCAO_FUNDO: Cor = cor(0xFDF3DC);
const CRITICO: Cor = cor(0xB42318);

/// Caractere → byte da WinAnsiEncoding (a das fontes simples do PDF). O resto vira "?".
pub(super) fn winansi(t: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(t.len());
    for c in t.chars() {
        let especial: Option<&[u8]> = match c {
            '−' => Some(b"-"),
            '≥' => Some(b">="),
            '≤' => Some(b"<="),
            '→' => Some(b"->"),
            '\u{a0}' | '\t' | '\n' => Some(b" "),
            _ => None,
        };
        if let Some(b) = especial {
            v.extend_from_slice(b);
            continue;
        }
        let u = c as u32;
        v.push(match u {
            0x20..=0x7E | 0xA0..=0xFF => u as u8,
            _ => match c {
                '€' => 0x80,
                '‚' => 0x82,
                '„' => 0x84,
                '…' => 0x85,
                '‰' => 0x89,
                '‘' => 0x91,
                '’' => 0x92,
                '“' => 0x93,
                '”' => 0x94,
                '•' => 0x95,
                '–' => 0x96,
                '—' => 0x97,
                '™' => 0x99,
                _ => b'?',
            },
        });
    }
    v
}

/// O inverso de [`winansi`] para os bytes 0x80 a 0x9F (o resto é Latin-1).
fn de_winansi(b: u8) -> Option<char> {
    Some(match b {
        0x80..=0x9F => match b {
            0x80 => '€',
            0x82 => '‚',
            0x84 => '„',
            0x85 => '…',
            0x89 => '‰',
            0x91 => '‘',
            0x92 => '’',
            0x93 => '“',
            0x94 => '”',
            0x95 => '•',
            0x96 => '–',
            0x97 => '—',
            0x99 => '™',
            _ => return None,
        },
        _ => b as char,
    })
}

pub(crate) struct Fonte {
    nome: &'static [u8],
    bytes: &'static [u8],
    /// Largura de cada byte (32 a 255), em milésimos do tamanho.
    larguras: Vec<f32>,
    caixa: Rect,
    ascendente: f32,
    descendente: f32,
    altura_maiuscula: f32,
}

impl Fonte {
    fn nova(nome: &'static [u8], bytes: &'static [u8]) -> Fonte {
        let face = ttf_parser::Face::parse(bytes, 0).expect("a fonte embutida é válida");
        let em = face.units_per_em() as f32;
        let esc = |v: f32| v * 1000.0 / em;
        let larguras = (32u8..=255)
            .map(|b| {
                de_winansi(b)
                    .and_then(|c| face.glyph_index(c))
                    .and_then(|g| face.glyph_hor_advance(g))
                    .map(|w| esc(w as f32))
                    .unwrap_or(0.0)
            })
            .collect();
        let bb = face.global_bounding_box();
        Fonte {
            nome,
            bytes,
            larguras,
            caixa: Rect::new(esc(bb.x_min as f32), esc(bb.y_min as f32), esc(bb.x_max as f32), esc(bb.y_max as f32)),
            ascendente: esc(face.ascender() as f32),
            descendente: esc(face.descender() as f32),
            altura_maiuscula: esc(face.capital_height().unwrap_or(700) as f32),
        }
    }

    pub(crate) fn largura(&self, t: &str, tamanho: f32) -> f32 {
        winansi(t).iter().map(|b| if *b >= 32 { self.larguras[(*b - 32) as usize] } else { 0.0 }).sum::<f32>() * tamanho / 1000.0
    }
}

/// Quebra o texto em linhas que cabem em `largura`.
pub(crate) fn quebrar(f: &Fonte, t: &str, tamanho: f32, largura: f32) -> Vec<String> {
    let mut linhas = Vec::new();
    for par in t.split('\n') {
        let mut atual = String::new();
        for palavra in par.split_whitespace() {
            let tentativa = if atual.is_empty() { palavra.to_string() } else { format!("{atual} {palavra}") };
            if f.largura(&tentativa, tamanho) <= largura || atual.is_empty() {
                atual = tentativa;
            } else {
                linhas.push(std::mem::take(&mut atual));
                atual = palavra.to_string();
            }
        }
        linhas.push(atual);
    }
    linhas
}

pub(crate) struct Doc {
    pub(crate) fontes: [Fonte; 2],
    paginas: Vec<Content>,
    pub(crate) y: f32,
}

impl Doc {
    pub(crate) fn novo() -> Doc {
        let mut d = Doc { fontes: [Fonte::nova(b"Geist-Regular", REGULAR), Fonte::nova(b"Geist-SemiBold", SEMI)], paginas: Vec::new(), y: TOPO };
        d.pagina();
        d
    }

    pub(crate) fn pagina(&mut self) {
        self.paginas.push(Content::new());
        self.y = TOPO;
    }

    fn c(&mut self) -> &mut Content {
        self.paginas.last_mut().expect("sempre há uma página")
    }

    /// Começa outra página se `altura` não cabe na atual.
    pub(crate) fn caber(&mut self, altura: f32) {
        if self.y - altura < BASE {
            self.pagina();
        }
    }

    pub(crate) fn escrever(&mut self, x: f32, y: f32, tamanho: f32, negrito: bool, cor: Cor, t: &str) {
        let fonte = if negrito { Name(b"F2") } else { Name(b"F1") };
        let bytes = winansi(t);
        let c = self.c();
        c.set_fill_rgb(cor.0, cor.1, cor.2);
        c.begin_text();
        c.set_font(fonte, tamanho);
        c.next_line(x, y);
        c.show(Str(&bytes));
        c.end_text();
    }

    /// Texto alinhado à direita em `x`.
    pub(crate) fn direita(&mut self, x: f32, y: f32, tamanho: f32, negrito: bool, cor: Cor, t: &str) {
        let w = self.fontes[negrito as usize].largura(t, tamanho);
        self.escrever(x - w, y, tamanho, negrito, cor, t);
    }

    pub(crate) fn caixa(&mut self, x: f32, y: f32, w: f32, h: f32, cor: Cor) {
        let c = self.c();
        c.set_fill_rgb(cor.0, cor.1, cor.2);
        c.rect(x, y, w, h);
        c.fill_nonzero();
    }

    pub(crate) fn fio(&mut self, y: f32) {
        let c = self.c();
        c.set_stroke_rgb(BORDA.0, BORDA.1, BORDA.2);
        c.set_line_width(0.6);
        c.move_to(MARGEM, y);
        c.line_to(LARG - MARGEM, y);
        c.stroke();
    }

    /// Parágrafo quebrado em linhas a partir de `x`, descendo `y`.
    pub(crate) fn paragrafo(&mut self, x: f32, largura: f32, tamanho: f32, negrito: bool, cor: Cor, t: &str) {
        let linhas = quebrar(&self.fontes[negrito as usize], t, tamanho, largura);
        for l in linhas {
            self.caber(tamanho * 1.45);
            self.y -= tamanho * 1.45;
            let y = self.y;
            self.escrever(x, y, tamanho, negrito, cor, &l);
        }
    }

    pub(crate) fn titulo(&mut self, t: &str) {
        self.caber(60.0);
        self.y -= 26.0;
        let y = self.y;
        self.caixa(MARGEM, y - 2.0, 3.0, 14.0, LIMA);
        self.escrever(MARGEM + 10.0, y, 13.0, true, TEXTO, t);
        self.y -= 6.0;
    }

    /// Fecha o documento: faixa de prévia no topo, rodapé e número da página em todas.
    pub(crate) fn terminar(mut self, titulo: &str, autor: &str, previa: bool) -> Vec<u8> {
        let n = self.paginas.len();
        let fontes = std::mem::take(&mut self.paginas);
        let mut paginas = Vec::with_capacity(n);
        for (i, c) in fontes.into_iter().enumerate() {
            self.paginas = vec![c];
            if previa {
                self.caixa(0.0, ALT - 34.0, LARG, 34.0, ATENCAO_FUNDO);
                self.escrever(MARGEM, ALT - 22.0, 10.0, true, ATENCAO, &format!("PRÉVIA · {PREVIA}"));
            }
            self.fio(46.0);
            self.escrever(MARGEM, 32.0, 8.0, false, TEXTO_2, RODAPE);
            self.direita(LARG - MARGEM, 32.0, 8.0, false, TEXTO_2, &format!("Ledvia · {}/{n}", i + 1));
            paginas.push(self.paginas.pop().expect("a página"));
        }

        let mut pdf = Pdf::new();
        let mut proximo = Ref::new(1);
        let mut novo = || proximo.bump();
        let (catalogo, arvore, info) = (novo(), novo(), novo());
        let mut ids_fonte = Vec::new();
        for f in &self.fontes {
            let (fonte, descritor, arquivo) = (novo(), novo(), novo());
            ids_fonte.push(fonte);
            let comprimido = miniz_oxide::deflate::compress_to_vec_zlib(f.bytes, 6);
            pdf.stream(arquivo, &comprimido).filter(Filter::FlateDecode).pair(Name(b"Length1"), f.bytes.len() as i32);
            pdf.font_descriptor(descritor)
                .name(Name(f.nome))
                .flags(FontFlags::NON_SYMBOLIC)
                .bbox(f.caixa)
                .italic_angle(0.0)
                .ascent(f.ascendente)
                .descent(f.descendente)
                .cap_height(f.altura_maiuscula)
                .stem_v(if f.nome == b"Geist-SemiBold" { 120.0 } else { 80.0 })
                .font_file2(arquivo);
            let mut d = pdf.indirect(fonte).dict();
            d.pair(Name(b"Type"), Name(b"Font"));
            d.pair(Name(b"Subtype"), Name(b"TrueType"));
            d.pair(Name(b"BaseFont"), Name(f.nome));
            d.pair(Name(b"FirstChar"), 32);
            d.pair(Name(b"LastChar"), 255);
            d.insert(Name(b"Widths")).array().items(f.larguras.iter().copied());
            d.pair(Name(b"Encoding"), Name(b"WinAnsiEncoding"));
            d.pair(Name(b"FontDescriptor"), descritor);
            d.finish();
        }
        let mut ids = Vec::new();
        for c in paginas {
            let (pagina, conteudo) = (novo(), novo());
            ids.push(pagina);
            pdf.stream(conteudo, &c.finish().into_vec());
            let mut p = pdf.page(pagina);
            p.media_box(Rect::new(0.0, 0.0, LARG, ALT)).parent(arvore).contents(conteudo);
            let mut r = p.resources();
            let mut fs = r.fonts();
            fs.pair(Name(b"F1"), ids_fonte[0]);
            fs.pair(Name(b"F2"), ids_fonte[1]);
            fs.finish();
            r.finish();
            p.finish();
        }
        pdf.pages(arvore).kids(ids.iter().copied()).count(ids.len() as i32);
        pdf.catalog(catalogo).pages(arvore);
        pdf.document_info(info).title(TextStr(titulo)).author(TextStr(autor)).creator(TextStr("Ledvia"));
        pdf.finish()
    }
}

impl Relatorio {
    /// O PDF "Guia de leitura" do pacote de revisão.
    pub fn guia_pdf(&self) -> Vec<u8> {
        let m = &self.metricas;
        let mut d = Doc::novo();
        let util = LARG - 2.0 * MARGEM;
        // capa
        d.y = TOPO - 6.0;
        let y = d.y;
        d.escrever(MARGEM, y, 10.0, false, TEXTO_2, &format!("Preparado por {}", self.escritorio));
        d.y -= 34.0;
        let y = d.y;
        d.caixa(MARGEM, y - 4.0, 4.0, 26.0, LIMA);
        d.escrever(MARGEM + 12.0, y, 22.0, true, TEXTO, "Guia de leitura do fechamento");
        d.y -= 8.0;
        d.paragrafo(MARGEM, util, 15.0, true, TEXTO, &self.cliente);
        let cnpj = self.cnpj.as_deref().filter(|c| !c.trim().is_empty()).map(|c| format!(" · CNPJ {}", crate::util::formatar_documento(c))).unwrap_or_default();
        d.paragrafo(MARGEM, util, 11.0, false, TEXTO_2, &format!("Fechamento de {}{cnpj}", mes_longo(&m.competencia)));
        d.y -= 14.0;
        match &self.revisado {
            None => {
                let linhas = quebrar(&d.fontes[0], "Os números ainda podem mudar até o contador aprovar o mês. O Excel e este guia saem marcados como prévia.", 10.0, util - 24.0);
                let h = 30.0 + linhas.len() as f32 * 14.0;
                let topo = d.y;
                d.caixa(MARGEM, topo - h, util, h, ATENCAO_FUNDO);
                d.escrever(MARGEM + 12.0, topo - 20.0, 12.0, true, ATENCAO, "PRÉVIA · ainda não revisada pelo contador");
                for (i, l) in linhas.iter().enumerate() {
                    d.escrever(MARGEM + 12.0, topo - 36.0 - i as f32 * 14.0, 10.0, false, ATENCAO, l);
                }
                d.y = topo - h;
            }
            Some((por, em)) => {
                d.paragrafo(MARGEM, util, 12.0, true, LIGACAO, &format!("Aprovado por {por} em {}", data_hora(em)));
            }
        }
        d.titulo("Resumo do mês");
        let col_valor = MARGEM + 330.0;
        for (rotulo, valor, onde, critico) in self.resumo_do_pacote() {
            d.caber(20.0);
            d.y -= 18.0;
            let y = d.y;
            d.escrever(MARGEM, y, 10.5, rotulo.starts_with("Resultado"), TEXTO, &rotulo);
            d.direita(col_valor, y, 10.5, true, if critico { CRITICO } else { TEXTO }, &valor);
            d.escrever(col_valor + 16.0, y, 8.5, false, TEXTO_2, &onde);
            d.fio(y - 6.0);
        }
        d.y -= 8.0;
        d.paragrafo(MARGEM, util, 9.0, false, TEXTO_2, &format!("Excel do pacote: {}. Cada total é uma fórmula viva; o valor calculado pelo código já vem gravado.", nome_arquivo(&self.cliente, &m.competencia, self.previa())));

        // o que conferir em cada aba
        d.pagina();
        d.titulo("O que conferir em cada aba do Excel");
        d.paragrafo(MARGEM, util, 10.0, false, TEXTO_2, "Comece pela aba Como ler: ela puxa os números de todas as outras e leva até cada uma com um clique.");
        for (aba, oque) in ABAS_GUIA {
            d.caber(44.0);
            d.y -= 8.0;
            d.paragrafo(MARGEM, util, 11.0, true, TEXTO, aba);
            d.paragrafo(MARGEM + 12.0, util - 12.0, 10.0, false, TEXTO_2, oque);
        }

        // pontos de atenção
        d.titulo("Pontos de atenção do mês");
        let pontos = self.pontos_de_atencao();
        if pontos.is_empty() {
            d.paragrafo(MARGEM, util, 10.0, false, TEXTO_2, "Nada pede atenção especial neste mês.");
        }
        for p in pontos {
            d.caber(48.0);
            d.y -= 16.0;
            let y = d.y;
            let tom = if p.tipo == "Olhe aqui" || p.tipo.starts_with("Alerta alto") || p.tipo == "Mudou depois" { ATENCAO } else { TEXTO };
            d.escrever(MARGEM, y, 10.5, true, tom, p.tipo);
            if p.centavos != 0 {
                d.direita(LARG - MARGEM, y, 10.5, true, TEXTO, &formatar_reais(p.centavos as f64 / 100.0));
            }
            d.paragrafo(MARGEM + 12.0, util - 12.0, 10.0, false, TEXTO, &p.texto);
            d.paragrafo(MARGEM + 12.0, util - 12.0, 8.5, false, TEXTO_2, &format!("Onde achar: {}", p.onde));
        }
        d.titulo("Como os números foram feitos");
        d.paragrafo(MARGEM, util, 10.0, false, TEXTO_2, &format!("{RODAPE}. A DRE, o DAS, a conciliação e os totais saem do motor da Ledvia; o texto do resumo pode ter sido escrito pela IA, e o escritório o revisa antes de aprovar o mês. O valor oficial do DAS é o do PGDAS-D."));
        d.terminar(&format!("Guia de leitura · {} · {}", self.cliente, mes_longo(&m.competencia)), &self.escritorio, self.previa())
    }

    /// Os números da capa do PDF: (rótulo, valor, onde no Excel, pede atenção).
    pub(super) fn resumo_do_pacote(&self) -> Vec<(String, String, String, bool)> {
        let m = &self.metricas;
        let r = |v: f64| formatar_reais(v);
        let mut v = vec![
            ("Receita".to_string(), r(m.receita), "Resumo".to_string(), false),
            ("Despesa".into(), r(m.despesa), "Resumo".into(), false),
            (if m.resultado < 0.0 { "Resultado (prejuízo)" } else { "Resultado (lucro)" }.into(), r(m.resultado), "DRE, linha Resultado".into(), m.resultado < 0.0),
            ("Saldo de caixa do mês".into(), r(m.caixa.saldo), "Resumo".into(), false),
        ];
        let Some(p) = &self.pacote else { return v };
        match &p.das {
            Ok(d) => v.push(("DAS estimado".into(), r(d.est.das_estimado), format!("Impostos (faixa {}, efetiva {})", d.est.faixa, motor::simples::pct(d.est.aliquota_efetiva, 2)), false)),
            Err(_) => v.push(("DAS estimado".into(), "—".into(), "Impostos: fora do Simples".into(), false)),
        }
        let sem: i64 = p.movimentos.iter().filter(|x| x.situacao == "sem lançamento").map(|x| x.centavos).sum();
        let qtd_sem = p.movimentos.iter().filter(|x| x.situacao == "sem lançamento").count();
        v.push(("Extrato sem lançamento".into(), r(sem as f64 / 100.0), format!("Conciliação ({})", qtd(qtd_sem as i64, "movimento", "movimentos")), qtd_sem > 0));
        let aj = |s: &str| p.ajustes.iter().filter(|x| x.situacao == s).map(|x| x.centavos).sum::<i64>() as f64 / 100.0;
        v.push(("Ajustes aprovados (efeito)".into(), r(aj("valendo")), "Ajustes".into(), false));
        v.push(("Ajustes a decidir (efeito)".into(), r(aj("a decidir")), "Ajustes".into(), aj("a decidir").abs() >= 0.005));
        v.push(("Pendências para aprovar".into(), p.pendencias.len().to_string(), "Pendências".into(), !p.pendencias.is_empty()));
        let feitos = p.checklist.iter().filter(|i| !matches!(i.situacao, "pendente" | "sem_extrato")).count();
        v.push(("Checklist concluído".into(), format!("{feitos} de {}", p.checklist.len()), "Checklist".into(), false));
        let a_gerar = p.guias.iter().filter(|g| g.situacao == "a_gerar").count();
        v.push(("Guias a gerar".into(), a_gerar.to_string(), format!("Obrigações (vencem em {})", mes_curto(&p.mes_guias)), false));
        v
    }

    /// O pacote inteiro num .zip: o Excel e o guia em PDF.
    pub fn zip(&self) -> Result<Vec<u8>, XlsxError> {
        use std::io::Write;
        let xlsx = self.xlsx()?;
        let pdf = self.guia_pdf();
        let (comp, previa) = (&self.metricas.competencia, self.previa());
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let op = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let erro = |e: zip::result::ZipError| XlsxError::ParameterError(format!("falha ao montar o .zip: {e}"));
        z.start_file(nome_arquivo(&self.cliente, comp, previa), op).map_err(erro)?;
        z.write_all(&xlsx).map_err(XlsxError::IoError)?;
        z.start_file(nome_do_pacote(&self.cliente, comp, previa, "pdf"), op).map_err(erro)?;
        z.write_all(&pdf).map_err(XlsxError::IoError)?;
        Ok(z.finish().map_err(erro)?.into_inner())
    }
}
