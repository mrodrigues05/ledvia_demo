//! Reforma tributária para empresas do Simples: ficar com o IBS/CBS dentro
//! do DAS ou recolher por fora (regime regular), a partir de 2027.
//!
//! A conta é toda daqui; a IA só explica. Base legal (resumo nosso, não texto
//! da lei; ver [`legislacao`]):
//! - LC 214/2025, art. 41, § 3º: a empresa do Simples pode optar por recolher
//!   IBS e CBS pelo regime regular, fora do DAS; o restante segue no DAS.
//! - LC 214/2025, art. 47, § 9º: quem compra de empresa do Simples que NÃO
//!   optou só toma crédito igual ao IBS/CBS pago dentro do DAS.
//! - LC 214/2025, art. 519 e Anexos XVIII a XXII: CBS e IBS tomam, na
//!   partilha do DAS, o lugar de PIS e Cofins.
//!
//! Aproximações (todas aparecem nas premissas):
//! - em 2027 e 2028 a fatia de CBS+IBS no DAS é a da partilha da Res. CGSN 196/2026 (Anexos I a V da
//!   Res. CGSN 140/2018; o V na redação da 199/2026), lida célula por célula em 31/12/2026: da 1ª à 5ª
//!   faixa é igual à soma de Cofins e PIS/Pasep de hoje; na 6ª faixa é só a CBS, menor, e o IBS não
//!   entra. Com o ISS no teto de 5% (5ª faixa dos Anexos III e IV) a fatia sobe na proporção, como na
//!   nota dos anexos. Fora de 2027 e 2028, a soma de Cofins e PIS/Pasep de hoje (de 2029 em diante o
//!   IBS cresce no lugar do ICMS e do ISS: a tela só simula 2027);
//! - o crédito por fora é a alíquota sobre as compras com crédito (custos e
//!   despesas sem folha, impostos e despesas financeiras), sem tratar
//!   fornecedores do Simples, que transferem crédito menor;
//! - não trata o sublimite de R$ 3,6 milhões: na 6ª faixa o ICMS, o ISS e o IBS ficam fora da conta.
//!
//! Alíquotas são parâmetros. A referência da CBS de 2027 (10,5%) foi fixada pelo
//! Senado em dez/2026 (Resolução 61/2026, segundo a imprensa especializada;
//! conferir no Diário Oficial). Conferir com um especialista tributário antes de
//! recomendar ao cliente.

use serde::{Deserialize, Serialize};

use crate::simples::{Aliquota, Fracao, arred, brl, pct};

/// Fatia de Cofins + PIS/Pasep na partilha do DAS de hoje, por anexo e faixa (LC 123/2006, redação da
/// LC 155/2016). Para 2027 e 2028, ver [`fatia_cbs_ibs_no_ano`].
pub fn fatia_cbs_ibs(anexo: &str, faixa: usize) -> Option<f64> {
    let p = crate::simples::reparticao(anexo, faixa)?;
    Some(arred(p[crate::simples::COFINS] + p[crate::simples::PIS], 6))
}

/// Fatia de CBS + IBS na partilha do DAS do ano, sem o teto do ISS: em 2027 e 2028, a da Res. CGSN
/// 196/2026 ([`cbs_e_ibs_2027`]); nos outros anos, [`fatia_cbs_ibs`].
pub fn fatia_cbs_ibs_no_ano(anexo: &str, faixa: usize, ano: i32) -> Option<f64> {
    match cbs_e_ibs_2027(anexo, faixa).filter(|_| (2027..=2028).contains(&ano)) {
        Some((cbs, ibs)) => Some(arred(cbs + ibs, 6)),
        None => fatia_cbs_ibs(anexo, faixa),
    }
}

/// (CBS, IBS) da partilha do DAS de 2027 e 2028, em frações do DAS: Res. CGSN 140/2018, Anexos I a V, na
/// redação da Res. CGSN 196/2026 (o V na da 199/2026), lidos célula por célula no Diário Oficial em
/// 31/12/2026 ([`crate::simples::reparticao_2027`]). Da 1ª à 5ª faixa a soma é a de Cofins + PIS/Pasep de
/// hoje; na 6ª faixa o IBS não entra (traço na tabela) e a CBS é menor (Anexo I: 34,02%, contra 34,40%).
pub fn cbs_e_ibs_2027(anexo: &str, faixa: usize) -> Option<(f64, f64)> {
    let p = crate::simples::reparticao_2027(anexo, faixa)?;
    Some((p[crate::simples::CBS] as f64 / 10_000.0, p[crate::simples::IBS] as f64 / 10_000.0))
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Parametros {
    pub ano: i32,
    /// Alíquota da CBS no ano (fração).
    pub cbs: f64,
    /// Alíquota do IBS no ano (fração).
    pub ibs: f64,
}

impl Default for Parametros {
    /// 2027: CBS = referência − 0,1 p.p. e IBS = 0,1% (LC 214/2025). Referência
    /// da CBS em 10,5%, fixada pelo Senado em dez/2026 (o TCU havia calculado 11,3%).
    fn default() -> Self {
        Parametros { ano: 2027, cbs: 0.104, ibs: 0.001 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Referencia {
    pub norma: String,
    pub dispositivo: String,
    /// Resumo nosso, não o texto da lei.
    pub resumo: String,
    pub link: String,
}

const LC214: &str = "https://www.planalto.gov.br/ccivil_03/leis/lcp/lcp214.htm";
const LC123: &str = "https://www.planalto.gov.br/ccivil_03/leis/lcp/lcp123.htm";

/// A legislação que cada passo cita. Base curada: resumo nosso e link oficial.
pub fn legislacao() -> Vec<Referencia> {
    let r = |norma: &str, dispositivo: &str, resumo: &str, link: &str| Referencia {
        norma: norma.into(),
        dispositivo: dispositivo.into(),
        resumo: resumo.into(),
        link: link.into(),
    };
    vec![
        r("LC 214/2025", "art. 41, § 3º", "A empresa do Simples pode optar por recolher IBS e CBS pelo regime regular, fora do DAS; os demais tributos continuam no DAS. A opção é semestral.", LC214),
        r("LC 214/2025", "art. 47, § 9º", "Quem compra de empresa do Simples que não fez a opção toma crédito só do valor de IBS e CBS pago dentro do DAS.", LC214),
        r("LC 214/2025", "art. 519 e Anexos XVIII a XXII", "Na partilha do DAS, CBS e IBS ocupam o lugar de PIS e Cofins a partir de 2027.", LC214),
        r("LC 214/2025", "arts. 343 a 346 (transição)", "Em 2027 e 2028 a CBS é a alíquota de referência menos 0,1 ponto e o IBS fica em 0,1%; o IBS sobe de 2029 a 2033.", LC214),
        r("LC 123/2006", "art. 18 e Anexos I a V", "Alíquota efetiva do DAS = (RBT12 × nominal − parcela a deduzir) ÷ RBT12, com a partilha por tributo em cada faixa.", LC123),
    ]
}

#[derive(Debug, Clone)]
pub struct Insumos<'a> {
    pub empresa: &'a str,
    pub anexo: &'a str,
    /// Receita bruta dos últimos 12 meses (RBT12), em reais.
    pub rbt12: f64,
    /// Compras com direito a crédito nos últimos 12 meses, em reais.
    pub compras_creditaveis: f64,
    /// Parte das vendas feita a empresas que tomam crédito (0 a 1).
    pub fracao_b2b: f64,
    pub parametros: Parametros,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Cenario {
    pub nome: String,
    /// O que a empresa paga em 12 meses (DAS + IBS/CBS por fora, se houver).
    pub custo_empresa: f64,
    /// Crédito de IBS/CBS que os clientes empresa tomam em 12 meses.
    pub credito_clientes: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Simulacao {
    pub empresa: String,
    pub parametros: Parametros,
    pub anexo: String,
    pub faixa: usize,
    pub aliquota_efetiva: f64,
    pub fatia_cbs_ibs: f64,
    pub fracao_b2b: f64,
    pub dentro: Cenario,
    pub por_fora: Cenario,
    /// por_fora − dentro (positivo = optar custa mais à empresa).
    pub custo_extra: f64,
    /// Crédito a mais que os clientes empresa ganham com a opção.
    pub credito_extra: f64,
    /// ficar_no_das | optar_por_fora | avaliar_com_clientes | confirmar_vendas (só em
    /// [`simular_faixa`], quando a indicação muda conforme os compradores a confirmar)
    pub indicacao: String,
    pub resumo: String,
    pub passos: Vec<String>,
    pub premissas: Vec<String>,
    pub legislacao: Vec<Referencia>,
}

/// Compara os dois caminhos em 12 meses.
pub fn simular(i: &Insumos) -> Result<Simulacao, String> {
    if i.rbt12 <= 0.0 {
        return Err("sem receita nos últimos 12 meses para simular".into());
    }
    let rbt12 = Fracao::de_reais(i.rbt12);
    // a tabela do ano simulado, a de março: em 2027 e 2028 a 6ª faixa tem a nominal 0,1 ponto menor (Res. CGSN
    // 196/2026), e janeiro e fevereiro de 2027 seguem a tabela de 2026 (Res. CGSN 200/2026)
    let Some(aliquota) = Aliquota::na_competencia(i.anexo, rbt12, &format!("{}-03", i.parametros.ano)) else {
        return Err("anexo inválido ou receita acima do limite do Simples".into());
    };
    let (faixa, ef) = (aliquota.faixa, arred(aliquota.valor(), 6));
    let p = i.parametros;
    // pesos da partilha em centésimos de ponto: (CBS + IBS, ISS) e a divisão, quando a tabela do ano foi lida
    let (peso, iss, divisao) = match crate::simples::reparticao_2027(i.anexo, faixa).filter(|_| (2027..=2028).contains(&p.ano)) {
        Some(t) => (t[crate::simples::CBS] + t[crate::simples::IBS], t[crate::simples::ISS], Some(t)),
        None => {
            let t = crate::simples::reparticao_centesimos(i.anexo, faixa).ok_or("anexo inválido")?;
            (t[crate::simples::COFINS] + t[crate::simples::PIS], t[crate::simples::ISS], None)
        }
    };
    let no_teto = aliquota.iss_no_teto(iss);
    // fatia do DAS: com o ISS no teto de 5%, a sobra vai em proporção para os outros (o DAS não muda)
    let fatia = if no_teto { arred(peso as f64 / 10_000.0 * (1.0 - crate::simples::TETO_ISS / aliquota.valor()) / (1.0 - iss as f64 / 10_000.0), 6) } else { peso as f64 / 10_000.0 };
    let aliq = p.cbs + p.ibs;
    let b2b = i.fracao_b2b.clamp(0.0, 1.0);
    let compras = i.compras_creditaveis.max(0.0);

    // o DAS sai da fração exata; `ef` é só para mostrar
    let das = aliquota.sobre(rbt12.num as i64) as f64 / 100.0;
    // RBT12 × efetiva × fatia, arredondado uma vez só (LC 123/2006, art. 18, § 1º-B)
    let no_das = aliquota.parte_sobre(peso, iss, rbt12.num as i64) as f64 / 100.0;
    let credito_dentro = arred(no_das * b2b, 2);

    let das_sem = arred(das - no_das, 2);
    let debito = arred(i.rbt12 * aliq, 2);
    let credito_compras = arred(compras * aliq, 2);
    let regular = arred((debito - credito_compras).max(0.0), 2);
    let custo_fora = arred(das_sem + regular, 2);
    let credito_fora = arred(debito * b2b, 2);

    let custo_extra = arred(custo_fora - das, 2);
    let credito_extra = arred(credito_fora - credito_dentro, 2);

    let passos = vec![
        format!("Receita dos últimos 12 meses (RBT12) = {}; Anexo {}, faixa {faixa}, alíquota efetiva {} (LC 123/2006, art. 18).", brl(i.rbt12), i.anexo, pct(ef, 4)),
        format!("DAS de 12 meses = {} × {} = {}.", brl(i.rbt12), pct(ef, 4), brl(das)),
        {
            let teto = if no_teto { format!("; com o ISS no teto de 5% da receita, a sobra vai em proporção aos outros tributos e a fatia fica em {}", pct(fatia, 2)) } else { String::new() };
            match divisao {
                Some(t) if t[crate::simples::IBS] == 0 => format!(
                    "Fatia de CBS dentro do DAS nesta faixa = {} (no lugar de PIS e Cofins; na {faixa}ª faixa o IBS não entra na partilha; Res. CGSN 140/2018, Anexo {}, na redação da Res. CGSN 196/2026){teto} → {} × {} = {}.",
                    pct(t[crate::simples::CBS] as f64 / 10_000.0, 2),
                    i.anexo,
                    brl(das),
                    pct(fatia, 2),
                    brl(no_das)
                ),
                Some(t) => format!(
                    "Fatia de CBS+IBS dentro do DAS nesta faixa = CBS {} + IBS {} = {} (no lugar de PIS e Cofins; Res. CGSN 140/2018, Anexo {}, na redação da Res. CGSN 196/2026){teto} → {} × {} = {}.",
                    pct(t[crate::simples::CBS] as f64 / 10_000.0, 2),
                    pct(t[crate::simples::IBS] as f64 / 10_000.0, 2),
                    pct(peso as f64 / 10_000.0, 2),
                    i.anexo,
                    brl(das),
                    pct(fatia, 2),
                    brl(no_das)
                ),
                None => format!("Fatia de CBS+IBS dentro do DAS nesta faixa = {} (no lugar de PIS e Cofins; LC 214/2025, art. 519){teto} → {} × {} = {}.", pct(peso as f64 / 10_000.0, 2), brl(das), pct(fatia, 2), brl(no_das)),
            }
        },
        format!("Ficando no DAS, os clientes empresa ({} das vendas) tomam crédito só desse valor: {} × {} = {} (LC 214/2025, art. 47, § 9º).", pct(b2b, 0), brl(no_das), pct(b2b, 0), brl(credito_dentro)),
        format!("Optando por fora (LC 214/2025, art. 41, § 3º), o DAS perde essa fatia: {} − {} = {}.", brl(das), brl(no_das), brl(das_sem)),
        format!("IBS/CBS por fora: débito {} × {} = {}; crédito das compras {} × {} = {}; a pagar = {}.", brl(i.rbt12), pct(aliq, 2), brl(debito), brl(compras), pct(aliq, 2), brl(credito_compras), brl(regular)),
        format!("Custo da empresa: no DAS {} · por fora {} + {} = {} → diferença {}.", brl(das), brl(das_sem), brl(regular), brl(custo_fora), brl(custo_extra)),
        format!("Crédito dos clientes empresa por fora = {} × {} = {} → {} a mais que no DAS.", brl(debito), pct(b2b, 0), brl(credito_fora), brl(credito_extra)),
    ];

    let (indicacao, resumo) = if custo_extra <= 0.0 {
        ("optar_por_fora", format!("Recolher IBS/CBS por fora custa {} a menos por ano e ainda dá {} a mais de crédito aos clientes empresa.", brl(-custo_extra), brl(credito_extra)))
    } else if b2b > 0.0 && credito_extra > custo_extra {
        ("avaliar_com_clientes", format!("Por fora a empresa paga {} a mais por ano, mas os clientes empresa ganham {} de crédito: vale conversar com eles sobre repassar parte disso no preço.", brl(custo_extra), brl(credito_extra)))
    } else {
        ("ficar_no_das", format!("Ficar no DAS economiza {} por ano; o crédito extra dos clientes ({}) não cobre a diferença.", brl(custo_extra), brl(credito_extra)))
    };

    let premissas = vec![
        format!("Alíquotas de {}: CBS {} e IBS {} (parâmetros editáveis; referência da CBS de 2027 em 10,5%, fixada pelo Senado em dez/2026).", p.ano, pct(p.cbs, 2), pct(p.ibs, 2)),
        "Fatia de CBS+IBS no DAS de 2027 e 2028 = a da partilha da Res. CGSN 196/2026 (Anexos I a V; o V na redação da Res. CGSN 199/2026), conferida célula por célula em 31/12/2026: da 1ª à 5ª faixa, igual à soma de Cofins + PIS/Pasep de hoje; na 6ª faixa, só a CBS, um pouco menor (Anexo I: 34,02% em vez de 34,40%), e o IBS fica fora da partilha. Em outro ano, a soma de Cofins + PIS/Pasep de hoje. Vale de março de 2027 em diante: em janeiro e fevereiro de 2027 seguem a tabela e o PIS/Cofins de 2026 (Res. CGSN 200/2026).".into(),
        crate::simples::AVISO_TABELA_2026.into(),
        "Receita e compras dos próximos 12 meses iguais às dos últimos 12.".into(),
        "Crédito integral das compras; fornecedores do Simples transferem crédito menor e reduzem esse valor.".into(),
        "Com o ISS no teto de 5% da receita (5ª faixa dos Anexos III e IV), a fatia de CBS+IBS sobe na proporção, como na nota dos anexos. Não trata o sublimite de R$ 3,6 milhões, receitas de mais de um anexo, imunidades nem reduções de alíquota por setor.".into(),
        "Conferir com um especialista tributário antes de recomendar a opção ao cliente.".into(),
    ];

    Ok(Simulacao {
        empresa: i.empresa.into(),
        parametros: p,
        anexo: i.anexo.into(),
        faixa,
        aliquota_efetiva: ef,
        fatia_cbs_ibs: fatia,
        fracao_b2b: b2b,
        dentro: Cenario { nome: "Ficar no DAS".into(), custo_empresa: das, credito_clientes: credito_dentro },
        por_fora: Cenario { nome: "IBS/CBS por fora".into(), custo_empresa: custo_fora, credito_clientes: credito_fora },
        custo_extra,
        credito_extra,
        indicacao: indicacao.into(),
        resumo,
        passos,
        premissas,
        legislacao: legislacao(),
    })
}

// ---------- decisão do semestre na carteira ----------

/// Quem compra do cliente, para saber se toma crédito de IBS/CBS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comprador {
    /// Toma crédito cheio: sociedade anônima, que a lei não deixa entrar no Simples
    /// (LC 123/2006, art. 3º, § 4º, X).
    Empresa,
    /// CPF, consumidor final ou condomínio: não toma crédito. (O condomínio edilício
    /// pode optar por ser contribuinte, LC 214/2025, art. 26: conferir caso a caso.)
    SemCredito,
    /// A confirmar: CNPJ de regime desconhecido (Ltda, ME e EPP podem estar no Simples, que
    /// não toma crédito cheio) ou comprador sem documento e sem pista no nome.
    Desconhecido,
}

/// "S.A." ou "S/A" escrito no nome, ou "S A" no fim. "SA" junto não vale: pode ser sigla ou sobrenome.
fn e_sociedade_anonima(nome: &str) -> bool {
    let n = nome.trim().to_lowercase();
    let palavras: Vec<&str> = n.split_whitespace().collect();
    let escrito = palavras.iter().skip(1).any(|p| matches!(p.trim_matches(|c: char| matches!(c, ',' | '-' | '(' | ')')), "s.a" | "s.a." | "s/a" | "s/a."));
    escrito || (palavras.len() >= 3 && palavras.ends_with(&["s", "a"]))
}

/// Classifica o comprador pelo documento e pelo nome. Regra conservadora: na dúvida fica
/// "desconhecido", e a decisão mostra a faixa entre os extremos e pede para confirmar.
pub fn comprador(nome: Option<&str>, documento: Option<&str>) -> Comprador {
    let doc = crate::util::doc_fiscal(documento.unwrap_or_default());
    if doc.len() == 11 && doc.bytes().all(|b| b.is_ascii_digit()) {
        return Comprador::SemCredito;
    }
    let nome = nome.unwrap_or_default();
    let n = crate::util::normalizar_texto(nome);
    let palavras: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect();
    let tem = |ps: &[&str]| ps.iter().any(|p| palavras.contains(p));
    // "Administradora de Condomínio Ltda" é empresa; o condomínio tem CNPJ e não toma crédito
    if tem(&["ltda", "me", "epp", "eireli", "slu"]) {
        return Comprador::Desconhecido;
    }
    if e_sociedade_anonima(nome) {
        return Comprador::Empresa;
    }
    let consumidor = tem(&["consumidor", "balcao"]) || n.contains("pessoa fisica");
    if tem(&["condominio"]) || (consumidor && !crate::util::e_cnpj(&doc)) {
        return Comprador::SemCredito;
    }
    Comprador::Desconhecido
}

/// Receita de 12 meses por tipo de comprador, em reais. `empresas` são só as que tomam
/// crédito cheio; `desconhecidas`, as vendas a confirmar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct VendasPorComprador {
    pub empresas: f64,
    pub sem_credito: f64,
    pub desconhecidas: f64,
}

impl VendasPorComprador {
    pub fn total(&self) -> f64 {
        self.empresas + self.sem_credito + self.desconhecidas
    }
    /// Parte das vendas a empresas: (mínima, estimada, máxima). Mínima conta o
    /// desconhecido como sem crédito; máxima, como empresa; a estimada é o meio da faixa,
    /// porque os compradores conhecidos não dizem o regime dos outros.
    pub fn faixa(&self) -> (f64, f64, f64) {
        let t = self.total();
        if t <= 0.0 {
            return (0.0, FRACAO_B2B_SEM_DADOS, 1.0);
        }
        let (min, max) = (self.empresas / t, (self.empresas + self.desconhecidas) / t);
        (arred(min, 4), arred((min + max) / 2.0, 4), arred(max, 4))
    }
    /// Reparte as vendas a confirmar: `parte` (0 a 1) vai a quem toma crédito, o resto não.
    pub fn confirmar(&self, parte: f64) -> Self {
        let com = arred(self.desconhecidas * parte.clamp(0.0, 1.0), 2);
        VendasPorComprador { empresas: arred(self.empresas + com, 2), sem_credito: arred(self.sem_credito + self.desconhecidas - com, 2), desconhecidas: 0.0 }
    }
}

/// Como os compradores foram separados, para as premissas das telas.
pub const PREMISSA_COMPRADORES: &str = "Compradores: só a S.A. conta como quem toma crédito cheio, porque a lei não a deixa entrar no Simples; CPF, consumidor final e condomínio não tomam crédito (o condomínio pode optar por ser contribuinte: conferir); os outros CNPJs, inclusive Ltda, ME e EPP, e os sem identificação ficam a confirmar e entram como faixa.";

/// Parte das vendas a empresas quando nada se sabe dos compradores.
pub const FRACAO_B2B_SEM_DADOS: f64 = 0.5;

/// Uma janela de opção pelo regime regular de IBS/CBS (datas AAAA-MM-DD).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Janela {
    pub abre: String,
    pub fecha: String,
    /// Semestre em que a opção vale.
    pub efeito_de: String,
    pub efeito_ate: String,
    pub descricao: String,
    /// antes | aberta
    pub situacao: String,
    /// Dias até abrir (antes) ou até fechar (aberta), contando hoje.
    pub dias: i64,
}

/// A próxima janela (ou a que está aberta) a partir de `hoje`. Março (1º a 31) vale
/// para julho a dezembro; setembro (1º a 30) para janeiro a junho do ano seguinte.
/// Em 2026 a de setembro foi até 30/10 (Resolução CGSN 194/2026). O calendário é do
/// CGSN e pode mudar: conferir no Portal do Simples a cada semestre.
pub fn proxima_janela(hoje: chrono::NaiveDate) -> Janela {
    use chrono::{Datelike, NaiveDate};
    let d = |a: i32, m: u32, dia: u32| NaiveDate::from_ymd_opt(a, m, dia).expect("data fixa válida");
    let mut candidatas = Vec::new();
    for a in hoje.year()..=hoje.year() + 1 {
        candidatas.push((d(a, 3, 1), d(a, 3, 31), d(a, 7, 1), d(a, 12, 31), format!("julho a dezembro de {a}")));
        let fim_set = if a == 2026 { d(a, 10, 30) } else { d(a, 9, 30) };
        candidatas.push((d(a, 9, 1), fim_set, d(a + 1, 1, 1), d(a + 1, 6, 30), format!("janeiro a junho de {}", a + 1)));
    }
    let (abre, fecha, de, ate, desc) = candidatas.into_iter().find(|c| c.1 >= hoje).expect("sempre há uma janela adiante");
    let aberta = hoje >= abre;
    let dias = if aberta { (fecha - hoje).num_days() + 1 } else { (abre - hoje).num_days() };
    Janela {
        abre: abre.to_string(),
        fecha: fecha.to_string(),
        efeito_de: de.to_string(),
        efeito_ate: ate.to_string(),
        descricao: desc,
        situacao: if aberta { "aberta" } else { "antes" }.into(),
        dias,
    }
}

/// A decisão de um cliente para o semestre da janela.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Decisao {
    /// optar_por_fora | avaliar_com_clientes | ficar_no_das | confirmar_vendas
    pub indicacao: String,
    /// Economia da empresa no semestre ao optar (positivo = optar custa menos).
    pub economia_semestre: f64,
    /// Crédito a mais dos clientes empresa no semestre ao optar.
    pub credito_extra_semestre: f64,
    /// O mesmo crédito nos extremos da faixa: só o mínimo é certo.
    #[serde(default)]
    pub credito_minimo_semestre: f64,
    #[serde(default)]
    pub credito_maximo_semestre: f64,
    pub b2b_minima: f64,
    pub b2b_estimada: f64,
    pub b2b_maxima: f64,
    pub resumo: String,
    pub passos: Vec<String>,
    /// Custo da empresa em 12 meses no DAS e por fora, com a fração estimada de vendas a empresas.
    #[serde(default)]
    pub custo_das_ano: f64,
    #[serde(default)]
    pub custo_por_fora_ano: f64,
}

/// O texto da indicação quando os compradores deixam o crédito numa faixa (`cmin` a `cmax`):
/// o que se promete é só o mínimo.
fn resumo_da_faixa(indicacao: &str, economia: f64, cmin: f64, cmax: f64, b: (f64, f64), periodo: &str) -> String {
    let fixo = cmin == cmax;
    match indicacao {
        "optar_por_fora" => {
            let credito = if fixo { brl(cmin) } else { format!("entre {} e {}", brl(cmin), brl(cmax)) };
            format!("Optar por fora economiza {} {periodo} e dá {credito} a mais de crédito aos clientes empresa.", brl(economia))
        }
        "avaliar_com_clientes" => {
            format!("Por fora custa {} a mais {periodo}, mas os clientes empresa ganham {}{} de crédito: conversar sobre o preço.", brl(-economia), if fixo { "" } else { "pelo menos " }, brl(cmin))
        }
        "ficar_no_das" => {
            format!("Ficar no DAS: optar custaria {} a mais {periodo} e o crédito extra ({}{}) não compensa.", brl(-economia), if fixo { "" } else { "no máximo " }, brl(cmax))
        }
        _ => format!(
            "Depende de quanto das vendas vai a empresas que tomam crédito ({} a {}): por fora custa {} a mais {periodo} e o crédito dos clientes fica entre {} e {}. Confirmar o regime dos compradores antes de recomendar.",
            pct(b.0, 1),
            pct(b.1, 1),
            brl(-economia),
            brl(cmin),
            brl(cmax)
        ),
    }
}

/// Junta as três simulações (vendas a empresas mínima, estimada e máxima). Se a
/// indicação muda dentro da faixa, a decisão é "confirmar as vendas a empresas":
/// o escritório pergunta ao cliente antes de recomendar.
pub fn decidir(vendas: &VendasPorComprador, min: &Simulacao, est: &Simulacao, max: &Simulacao, janela: &Janela) -> Decisao {
    let (bmin, best, bmax) = vendas.faixa();
    let economia = arred(-est.custo_extra / 2.0, 2);
    let credito = arred(est.credito_extra / 2.0, 2);
    let (cmin, cmax) = (arred(min.credito_extra / 2.0, 2), arred(max.credito_extra / 2.0, 2));
    let estavel = min.indicacao == est.indicacao && est.indicacao == max.indicacao;
    let indicacao = if estavel { est.indicacao.clone() } else { "confirmar_vendas".into() };
    let mut passos = vec![
        format!(
            "Vendas de 12 meses: {} a empresas que tomam crédito, {} sem crédito e {} a confirmar (CNPJ de regime desconhecido ou comprador sem identificação).",
            brl(vendas.empresas),
            brl(vendas.sem_credito),
            brl(vendas.desconhecidas)
        ),
        if bmin == bmax {
            format!("Parte das vendas a empresas que tomam crédito: {} (nenhum comprador a confirmar).", pct(best, 1))
        } else {
            format!("Parte das vendas a empresas que tomam crédito: entre {} e {}; a conta abaixo usa o meio, {}.", pct(bmin, 1), pct(bmax, 1), pct(best, 1))
        },
        format!(
            "Com {}: no DAS {} por ano, por fora {} → diferença {} por ano, {} no semestre ({}).",
            pct(best, 1),
            brl(est.dentro.custo_empresa),
            brl(est.por_fora.custo_empresa),
            brl(est.custo_extra),
            brl(-economia),
            janela.descricao
        ),
        if bmin == bmax {
            format!("Crédito a mais dos clientes empresa por fora: {} por ano, {} no semestre.", brl(est.credito_extra), brl(credito))
        } else {
            format!("Crédito a mais dos clientes empresa por fora, no semestre: entre {} e {}, conforme os compradores a confirmar.", brl(cmin), brl(cmax))
        },
    ];
    if !estavel && bmax > 0.0 && max.credito_extra > 0.0 {
        // o crédito cresce na proporção das vendas a quem toma crédito
        let cheio = max.credito_extra / bmax;
        passos.push(format!(
            "O crédito só cobre o custo se mais de {} das vendas forem a empresas que tomam crédito: {} ÷ {} por ano.",
            pct(est.custo_extra / cheio, 1),
            brl(est.custo_extra),
            brl(cheio)
        ));
    }
    if !estavel {
        passos.push(format!(
            "A indicação muda dentro da faixa: com {} fica \"{}\", com {} fica \"{}\".",
            pct(bmin, 1),
            rotulo(&min.indicacao),
            pct(bmax, 1),
            rotulo(&max.indicacao)
        ));
    }
    let resumo = resumo_da_faixa(&indicacao, economia, cmin, cmax, (bmin, bmax), "no semestre");
    Decisao {
        indicacao,
        economia_semestre: economia,
        credito_extra_semestre: credito,
        credito_minimo_semestre: cmin,
        credito_maximo_semestre: cmax,
        b2b_minima: bmin,
        b2b_estimada: best,
        b2b_maxima: bmax,
        resumo,
        passos,
        custo_das_ano: est.dentro.custo_empresa,
        custo_por_fora_ano: est.por_fora.custo_empresa,
    }
}

/// Nome da indicação em português, para os textos.
pub fn rotulo(indicacao: &str) -> &'static str {
    match indicacao {
        "optar_por_fora" => "optar por fora",
        "avaliar_com_clientes" => "avaliar com os clientes",
        "ficar_no_das" => "ficar no DAS",
        _ => "confirmar os compradores",
    }
}

/// As simulações com a parte mínima, estimada e máxima de vendas a quem toma crédito. Se há
/// comprador a confirmar, a estimada diz a faixa; se a indicação muda nela, pede para confirmar.
pub fn simular_faixa(i: &Insumos, vendas: &VendasPorComprador) -> Result<(Simulacao, Simulacao, Simulacao), String> {
    let (bmin, best, bmax) = vendas.faixa();
    let sim = |b2b: f64| simular(&Insumos { fracao_b2b: b2b, ..i.clone() });
    let (min, mut est, max) = (sim(bmin)?, sim(best)?, sim(bmax)?);
    if bmin < bmax {
        if min.indicacao != max.indicacao || min.indicacao != est.indicacao {
            est.indicacao = "confirmar_vendas".into();
        }
        est.resumo = resumo_da_faixa(&est.indicacao, -est.custo_extra, min.credito_extra, max.credito_extra, (bmin, bmax), "por ano");
    }
    Ok((min, est, max))
}

/// As três simulações (vendas a empresas mínima, estimada e máxima) e a decisão do
/// semestre da janela. Devolve também a simulação estimada, com a conta do ano.
pub fn decidir_semestre(
    empresa: &str,
    anexo: &str,
    rbt12: f64,
    compras: f64,
    vendas: &VendasPorComprador,
    parametros: Parametros,
    janela: &Janela,
) -> Result<(Decisao, Simulacao), String> {
    let (a, b, c) = simular_faixa(&Insumos { empresa, anexo, rbt12, compras_creditaveis: compras, fracao_b2b: 0.0, parametros }, vendas)?;
    Ok((decidir(vendas, &a, &b, &c, janela), b))
}

/// Contagem da carteira por indicação.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TotaisDecisao {
    pub clientes_simples: usize,
    pub optar_por_fora: usize,
    pub avaliar_com_clientes: usize,
    pub ficar_no_das: usize,
    pub confirmar_vendas: usize,
    pub sem_dados: usize,
    /// Soma da economia no semestre de quem tem "optar por fora".
    pub economia_semestre: f64,
}

impl TotaisDecisao {
    pub fn somar<'a>(decisoes: impl IntoIterator<Item = Option<&'a Decisao>>) -> Self {
        let mut t = TotaisDecisao::default();
        for d in decisoes {
            t.clientes_simples += 1;
            match d.map(|d| d.indicacao.as_str()) {
                Some("optar_por_fora") => {
                    t.optar_por_fora += 1;
                    t.economia_semestre += d.map(|d| d.economia_semestre).unwrap_or(0.0);
                }
                Some("avaliar_com_clientes") => t.avaliar_com_clientes += 1,
                Some("ficar_no_das") => t.ficar_no_das += 1,
                Some(_) => t.confirmar_vendas += 1,
                None => t.sem_dados += 1,
            }
        }
        t.economia_semestre = arred(t.economia_semestre, 2);
        t
    }
}

/// Ordem da lista: optar por fora, confirmar, avaliar, ficar no DAS e sem dados;
/// dentro de cada grupo, o maior valor em jogo primeiro.
pub fn comparar_decisoes(a: Option<&Decisao>, b: Option<&Decisao>) -> std::cmp::Ordering {
    let grupo = |d: Option<&Decisao>| match d.map(|d| d.indicacao.as_str()) {
        Some("optar_por_fora") => 0,
        Some("confirmar_vendas") => 1,
        Some("avaliar_com_clientes") => 2,
        Some(_) => 3,
        None => 4,
    };
    let valor = |d: Option<&Decisao>| d.map(|d| d.economia_semestre.abs().max(d.credito_extra_semestre)).unwrap_or(0.0);
    grupo(a).cmp(&grupo(b)).then_with(|| valor(b).total_cmp(&valor(a)))
}

// ---------- calculadora da carteira: notas soltas, sem banco ----------

/// Uma nota de venda ou de compra (ou uma linha de planilha).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Nota {
    /// AAAA-MM-DD; só o mês importa. Sem data, a nota entra sem janela de 12 meses.
    #[serde(default)]
    pub data: Option<String>,
    /// CNPJ ou CPF da outra parte (o comprador, na venda).
    #[serde(default)]
    pub documento: Option<String>,
    #[serde(default)]
    pub nome: Option<String>,
    pub valor: f64,
}

/// Uma empresa do Simples na calculadora: as notas lidas ou os totais digitados.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EmpresaCalculadora {
    pub chave: String,
    pub nome: String,
    pub anexo: String,
    /// RBT12 do último PGDAS-D; sem ele, a soma das vendas de 12 meses.
    #[serde(default)]
    pub rbt12: Option<f64>,
    /// Compras com crédito de 12 meses; sem elas, a soma das notas de compra.
    #[serde(default)]
    pub compras: Option<f64>,
    #[serde(default)]
    pub vendas: Vec<Nota>,
    #[serde(default)]
    pub notas_compra: Vec<Nota>,
    /// Vendas já separadas por comprador (digitadas), quando não há notas.
    #[serde(default)]
    pub vendas_por_comprador: Option<VendasPorComprador>,
    /// Parte (0 a 1) das vendas a confirmar que vai a quem toma crédito, dita pelo contador.
    #[serde(default)]
    pub parte_com_credito: Option<f64>,
}

/// O resultado de uma empresa, com a origem de cada número.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinhaCalculadora {
    pub chave: String,
    pub nome: String,
    pub anexo: String,
    pub rbt12: f64,
    /// informado | notas | notas_anualizado | digitado
    pub rbt12_origem: String,
    pub compras: f64,
    /// informado | notas | notas_anualizado | sem_compras
    pub compras_origem: String,
    /// Notas de venda usadas e meses com venda na janela de 12 meses.
    pub notas: usize,
    pub meses: usize,
    /// Primeiro e último mês da janela de 12 meses (AAAA-MM), quando as notas têm data.
    pub de: Option<String>,
    pub ate: Option<String>,
    /// Já com a parte que o contador confirmou, se ele confirmou.
    pub vendas: VendasPorComprador,
    /// Vendas a comprador de regime desconhecido, antes de o contador confirmar.
    #[serde(default)]
    pub a_confirmar: f64,
    pub decisao: Option<Decisao>,
    /// A simulação com a parte estimada de vendas a empresas: a conta do ano.
    pub simulacao: Option<Simulacao>,
    /// Por que não deu para decidir.
    pub motivo: Option<String>,
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CarteiraCalculada {
    pub janela: Janela,
    pub parametros: Parametros,
    pub itens: Vec<LinhaCalculadora>,
    pub totais: TotaisDecisao,
    pub premissas: Vec<String>,
}

fn mes_da_data(data: Option<&str>) -> Option<&str> {
    let m = data?.get(..7)?;
    crate::util::somar_meses(m, 0).filter(|c| c == m).map(|_| m)
}

/// Decide a próxima janela para cada empresa a partir das notas (ou dos totais).
/// As vendas valem pelos 12 meses até o último mês com nota; com menos meses, a
/// receita e as compras são anualizadas (média × 12), como no RBT12 proporcional.
pub fn calcular_carteira(empresas: &[EmpresaCalculadora], hoje: chrono::NaiveDate, parametros: Parametros) -> CarteiraCalculada {
    let janela = proxima_janela(hoje);
    let mut itens: Vec<LinhaCalculadora> = empresas.iter().map(|e| linha_calculadora(e, parametros, &janela)).collect();
    itens.sort_by(|a, b| comparar_decisoes(a.decisao.as_ref(), b.decisao.as_ref()).then_with(|| a.nome.cmp(&b.nome)));
    let totais = TotaisDecisao::somar(itens.iter().map(|l| l.decisao.as_ref()));
    let premissas = vec![
        format!("CBS {} e IBS {} em {} (LC 214/2025; referência da CBS em 10,5%, fixada pelo Senado em dez/2026).", pct(parametros.cbs, 2), pct(parametros.ibs, 2), parametros.ano),
        "RBT12: o do último PGDAS-D, quando informado; senão, a soma das notas de venda dos 12 meses até o último mês com nota (média × 12 se houver menos meses).".into(),
        "Receita e compras dos próximos 12 meses iguais às dos últimos 12; o semestre é metade do ano.".into(),
        PREMISSA_COMPRADORES.into(),
        crate::simples::AVISO_TABELA_2026.into(),
        "Compras com crédito: as informadas ou a soma das notas de compra. Serviços, aluguel e energia sem nota eletrônica precisam ser somados à mão.".into(),
        "Se a empresa já optou na janela anterior, conferir no Portal do Simples se a opção continua valendo.".into(),
        "Calendário das janelas do CGSN e alíquotas a conferir a cada semestre; recomendar só depois de um especialista tributário revisar.".into(),
    ];
    CarteiraCalculada { janela, parametros, itens, totais, premissas }
}

fn linha_calculadora(e: &EmpresaCalculadora, parametros: Parametros, janela: &Janela) -> LinhaCalculadora {
    let mut avisos = Vec::new();
    // janela de 12 meses das notas de venda
    let ultimo = e.vendas.iter().filter_map(|n| mes_da_data(n.data.as_deref())).max().map(str::to_string);
    let inicio = ultimo.as_deref().and_then(|u| crate::util::somar_meses(u, -11));
    let na_janela = |n: &Nota| match (mes_da_data(n.data.as_deref()), inicio.as_deref(), ultimo.as_deref()) {
        (Some(m), Some(i), Some(u)) => m >= i && m <= u,
        _ => true,
    };
    let usadas: Vec<&Nota> = e.vendas.iter().filter(|n| na_janela(n)).collect();
    let fora = e.vendas.len() - usadas.len();
    if fora > 0 {
        avisos.push(format!("{fora} nota(s) de venda anteriores a {} ficaram de fora dos 12 meses.", inicio.as_deref().map(mes_ano).unwrap_or_default()));
    }
    let mut meses: Vec<&str> = usadas.iter().filter_map(|n| mes_da_data(n.data.as_deref())).collect();
    meses.sort_unstable();
    meses.dedup();
    let meses = meses.len();

    let mut vendas = VendasPorComprador::default();
    for n in &usadas {
        match comprador(n.nome.as_deref(), n.documento.as_deref()) {
            Comprador::Empresa => vendas.empresas += n.valor,
            Comprador::SemCredito => vendas.sem_credito += n.valor,
            Comprador::Desconhecido => vendas.desconhecidas += n.valor,
        }
    }
    let digitado = usadas.is_empty() && e.vendas_por_comprador.is_some();
    if digitado {
        vendas = e.vendas_por_comprador.unwrap_or_default();
    }
    vendas = VendasPorComprador { empresas: arred(vendas.empresas, 2), sem_credito: arred(vendas.sem_credito, 2), desconhecidas: arred(vendas.desconhecidas, 2) };
    let a_confirmar = vendas.desconhecidas;
    if let Some(parte) = e.parte_com_credito.filter(|p| p.is_finite()) {
        vendas = vendas.confirmar(parte);
    }
    let soma = arred(vendas.total(), 2);
    // menos de 12 meses de notas: anualiza receita e compras (média × 12)
    let fator = if !digitado && (1..12).contains(&meses) { 12.0 / meses as f64 } else { 1.0 };

    let (rbt12, rbt12_origem) = match e.rbt12.filter(|r| *r > 0.0) {
        Some(r) => (arred(r, 2), "informado"),
        None if digitado => (soma, "digitado"),
        None if fator > 1.0 => {
            avisos.push(format!("Só {meses} mês(es) com nota de venda: receita anualizada ({} × 12 ÷ {meses}). Informe o RBT12 do PGDAS-D para afinar.", brl(soma)));
            (arred(soma * fator, 2), "notas_anualizado")
        }
        None => (soma, "notas"),
    };
    let compras_notas: f64 = e.notas_compra.iter().filter(|n| na_janela(n)).map(|n| n.valor).sum();
    let (compras, compras_origem) = match e.compras.filter(|c| *c >= 0.0) {
        Some(c) => (arred(c, 2), "informado"),
        None if e.notas_compra.is_empty() => {
            avisos.push("Sem compras informadas: por fora a empresa fica sem crédito das compras e a conta pende para o DAS.".into());
            (0.0, "sem_compras")
        }
        None if fator > 1.0 => (arred(compras_notas * fator, 2), "notas_anualizado"),
        None => (arred(compras_notas, 2), "notas"),
    };

    let mut l = LinhaCalculadora {
        chave: e.chave.clone(),
        nome: e.nome.clone(),
        anexo: e.anexo.clone(),
        rbt12,
        rbt12_origem: rbt12_origem.into(),
        compras,
        compras_origem: compras_origem.into(),
        notas: usadas.len(),
        meses,
        de: inicio,
        ate: ultimo,
        vendas,
        a_confirmar,
        decisao: None,
        simulacao: None,
        motivo: None,
        avisos,
    };
    if !["I", "II", "III", "IV", "V"].contains(&e.anexo.as_str()) {
        l.motivo = Some("Escolha o anexo do Simples (I a V).".into());
        return l;
    }
    if soma <= 0.0 {
        l.motivo = Some("Sem vendas: envie as notas de venda de 12 meses ou digite os totais.".into());
        return l;
    }
    match decidir_semestre(&e.nome, &e.anexo, rbt12, compras, &vendas, parametros, janela) {
        Ok((d, s)) => {
            l.decisao = Some(d);
            l.simulacao = Some(s);
        }
        Err(m) => l.motivo = Some(m),
    }
    l
}

fn mes_ano(c: &str) -> String {
    match c.split_once('-') {
        Some((a, m)) => format!("{m}/{a}"),
        None => c.to_string(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::simples::aliquota_efetiva;

    fn ins(anexo: &'static str, rbt12: f64, compras: f64, b2b: f64) -> Insumos<'static> {
        Insumos { empresa: "X", anexo, rbt12, compras_creditaveis: compras, fracao_b2b: b2b, parametros: Parametros::default() }
    }

    #[test]
    fn fatias_conferidas_com_a_lc_214() {
        // Anexo I: CBS 15,33 + IBS 0,17 = 15,50; Anexo III faixa 1: 15,43 + 0,17 = 15,60
        assert!((fatia_cbs_ibs("I", 1).unwrap() - 0.155).abs() < 1e-9);
        assert!((fatia_cbs_ibs("III", 1).unwrap() - 0.156).abs() < 1e-9);
        assert!(fatia_cbs_ibs("V", 7).is_none());
        assert!(fatia_cbs_ibs("VI", 1).is_none());
    }

    /// Res. CGSN 140/2018, Anexos I a V na redação da Res. CGSN 196/2026 (o V na da 199/2026), lidos célula
    /// por célula em 31/12/2026: na 6ª faixa de 2027 e 2028 o IBS não entra na partilha (traço na coluna
    /// IBS) e a coluna CBS é menor que Cofins + PIS/Pasep de hoje; a nominal é 0,1 ponto menor.
    #[test]
    fn sexta_faixa_de_2027_com_a_cbs_do_texto() {
        // coluna CBS da 6ª faixa de cada anexo; coluna IBS com traço
        assert_eq!(cbs_e_ibs_2027("I", 6), Some((0.3402, 0.0)));
        assert_eq!(cbs_e_ibs_2027("II", 6), Some((0.2522, 0.0)));
        assert_eq!(cbs_e_ibs_2027("III", 6), Some((0.1929, 0.0)));
        assert_eq!(cbs_e_ibs_2027("IV", 6), Some((0.247, 0.0)));
        assert_eq!(cbs_e_ibs_2027("V", 6), Some((0.1978, 0.0)));
        // colunas CBS e IBS de outras faixas
        assert_eq!(cbs_e_ibs_2027("I", 3), Some((0.1533, 0.0017)));
        assert_eq!(cbs_e_ibs_2027("II", 1), Some((0.1385, 0.0015)));
        assert_eq!(cbs_e_ibs_2027("III", 2), Some((0.1691, 0.0019)));
        assert_eq!(cbs_e_ibs_2027("IV", 1), Some((0.2126, 0.0024)));
        assert_eq!(cbs_e_ibs_2027("V", 3), Some((0.1795, 0.002)));
        assert_eq!(cbs_e_ibs_2027("VI", 1), None);
        // da 1ª à 5ª faixa a soma é a de Cofins + PIS/Pasep de hoje; na 6ª, menor
        for a in ["I", "II", "III", "IV", "V"] {
            for f in 1..=5 {
                assert!((fatia_cbs_ibs_no_ano(a, f, 2027).unwrap() - fatia_cbs_ibs(a, f).unwrap()).abs() < 1e-9, "Anexo {a}, {f}ª faixa");
            }
            assert!(fatia_cbs_ibs_no_ano(a, 6, 2028).unwrap() < fatia_cbs_ibs(a, 6).unwrap());
        }
        assert_eq!(fatia_cbs_ibs_no_ano("I", 6, 2029), Some(0.344));
        // RBT12 de R$ 4,2 milhões no Anexo I: DAS de 12 meses = 4.200.000 × 18,9% − 378.000 = 415.800,00 (pela
        // tabela de 2026 seriam 420.000,00); só CBS de 34,02% → 141.455,16 (a V8 somava IBS de 0,38%: 143.035,20)
        let s = simular(&ins("I", 4_200_000.0, 0.0, 1.0)).unwrap();
        assert_eq!((s.faixa, s.dentro.custo_empresa, s.fatia_cbs_ibs, s.dentro.credito_clientes), (6, 415_800.0, 0.3402, 141_455.16));
        assert!(s.passos.iter().any(|p| p.contains("Fatia de CBS dentro do DAS nesta faixa = 34,02%") && p.contains("o IBS não entra") && p.contains("R$ 141.455,16")), "{:?}", s.passos);
        // Anexo II, 6ª faixa: 4.200.000 × 29,9% − 720.000 = 535.800,00; CBS 25,22% → 135.128,76 (com 25,50%, 136.629,00)
        let s = simular(&ins("II", 4_200_000.0, 0.0, 1.0)).unwrap();
        assert_eq!((s.dentro.custo_empresa, s.dentro.credito_clientes), (535_800.0, 135_128.76));
        // de 2029 em diante a 6ª faixa volta à nominal da tabela e a divisão de 2027 não aparece
        let s = simular(&Insumos { parametros: Parametros { ano: 2029, ..Parametros::default() }, ..ins("I", 4_200_000.0, 0.0, 0.0) }).unwrap();
        assert_eq!(s.dentro.custo_empresa, 420_000.0);
        assert!(!s.passos.iter().any(|p| p.contains("CBS 34,02%")));
    }

    /// Notas da 5ª faixa dos Anexos III e IV (Res. CGSN 196/2026; LC 123/2006, art. 18, § 1º-B, I): o ISS
    /// para em 5% da receita e a sobra vai em proporção para os tributos federais e o IBS.
    #[test]
    fn fatia_com_o_iss_no_teto() {
        // Anexo III, RBT12 de R$ 3 milhões: efetiva de 16,812%; DAS de 504.360,00; CBS + IBS = (16,812% − 5%)
        // × 15,60 ÷ 66,50 da receita = 83.128,06 (sem o teto, 15,60% do DAS: 78.680,16)
        let s = simular(&ins("III", 3_000_000.0, 0.0, 1.0)).unwrap();
        assert_eq!((s.faixa, s.dentro.custo_empresa, s.dentro.credito_clientes, s.fatia_cbs_ibs), (5, 504_360.0, 83_128.06, 0.164819));
        assert!(s.passos.iter().any(|p| p.contains("CBS 15,43% + IBS 0,17% = 15,60%") && p.contains("teto de 5%") && p.contains("16,48%")), "{:?}", s.passos);
        // Anexo IV, RBT12 de R$ 3 milhões: efetiva de 15,874%; 22,00 ÷ 60,00 de 10,874% da receita = 119.614,00
        let s = simular(&ins("IV", 3_000_000.0, 0.0, 1.0)).unwrap();
        assert_eq!((s.dentro.custo_empresa, s.dentro.credito_clientes, s.fatia_cbs_ibs), (476_220.0, 119_614.0, 0.251174));
        // abaixo do teto nada muda: Anexo III, 4ª faixa
        let s = simular(&ins("III", 1_000_000.0, 0.0, 1.0)).unwrap();
        assert!(!s.passos.iter().any(|p| p.contains("teto de 5%")) && (s.fatia_cbs_ibs - 0.166).abs() < 1e-12);
    }

    #[test]
    fn conta_fecha() {
        let s = simular(&ins("III", 1_000_000.0, 300_000.0, 0.8)).unwrap();
        let (faixa, _, _, ef) = aliquota_efetiva("III", 1_000_000.0).unwrap();
        assert_eq!(faixa, 4);
        let das = arred(1_000_000.0 * ef, 2);
        assert_eq!(s.dentro.custo_empresa, das);
        let fatia = fatia_cbs_ibs("III", 4).unwrap();
        let esperado_fora = arred(das - arred(das * fatia, 2), 2) + arred(1_000_000.0 * 0.105 - 300_000.0 * 0.105, 2);
        assert!((s.por_fora.custo_empresa - esperado_fora).abs() < 0.02);
        assert!((s.custo_extra - (s.por_fora.custo_empresa - das)).abs() < 0.02);
        assert_eq!(s.passos.len(), 8);
        assert!(s.legislacao.iter().any(|r| r.dispositivo.contains("47")));
    }

    #[test]
    fn indicacoes() {
        // muita compra com crédito: por fora fica mais barato
        assert_eq!(simular(&ins("I", 600_000.0, 580_000.0, 0.5)).unwrap().indicacao, "optar_por_fora");
        // serviço sem compras e só pessoa física: fica no DAS
        assert_eq!(simular(&ins("III", 600_000.0, 0.0, 0.0)).unwrap().indicacao, "ficar_no_das");
        // serviço B2B: crédito dos clientes supera o custo extra
        let s = simular(&ins("III", 600_000.0, 200_000.0, 1.0)).unwrap();
        assert_eq!(s.indicacao, "avaliar_com_clientes", "{s:?}");
    }

    #[test]
    fn sem_receita_ou_acima_do_limite() {
        assert!(simular(&ins("III", 0.0, 0.0, 0.0)).is_err());
        assert!(simular(&ins("III", 5_000_000.0, 0.0, 0.0)).is_err());
    }
    #[test]
    fn comprador_pelo_documento_e_pelo_nome() {
        // CNPJ sem regime conhecido, ME, EPP e Ltda podem estar no Simples: não se sabe se tomam crédito
        assert_eq!(comprador(None, Some("12.345.678/0001-90")), Comprador::Desconhecido);
        assert_eq!(comprador(Some("Padaria Sol ME"), None), Comprador::Desconhecido);
        assert_eq!(comprador(Some("Padaria Sol EPP"), Some("12345678000190")), Comprador::Desconhecido);
        assert_eq!(comprador(Some("Mercado Bom Preço Ltda"), None), Comprador::Desconhecido);
        // sociedade anônima não pode estar no Simples: toma crédito, com ou sem o CNPJ
        for n in ["Rede Farma Mais S.A.", "Rede Farma S/A", "REDE FARMA S.A. FILIAL 3", "REDE FARMA S A"] {
            assert_eq!(comprador(Some(n), Some("12345678000190")), Comprador::Empresa, "{n}");
            assert_eq!(comprador(Some(n), None), Comprador::Empresa, "{n}");
        }
        // sobrenome e sigla parecidos não provam nada
        for n in ["Padaria do Sá", "PADARIA SA", "A.S.A. Comércio", "Loja S A Ferreira"] {
            assert_eq!(comprador(Some(n), Some("12345678000190")), Comprador::Desconhecido, "{n}");
        }
        assert_eq!(comprador(Some("Fulano"), Some("123.456.789-00")), Comprador::SemCredito);
        // CNPJ com letras: sem elas sobrariam 9 ou 11 posições (e 11 parecia CPF)
        for d in ["12.ABC.345/01DE-35", "12.345.67A/0B01-35", "1A.345.67B/0C01-35"] {
            assert_eq!(comprador(Some("Nova Empresa"), Some(d)), Comprador::Desconhecido, "{d}");
        }
        assert_eq!(comprador(Some("Consumidor final (balcão)"), None), Comprador::SemCredito);
        assert_eq!(comprador(Some("Condomínio Jardim das Flores"), None), Comprador::SemCredito);
        assert_eq!(comprador(Some("Condomínio Jardim das Flores"), Some("34343434000134")), Comprador::SemCredito);
        assert_eq!(comprador(Some("Restaurante Sabor & Arte"), None), Comprador::Desconhecido);
        assert_eq!(comprador(None, None), Comprador::Desconhecido);
    }

    #[test]
    fn faixa_de_vendas_a_empresas() {
        // a estimada é o meio da faixa: os conhecidos não dizem nada do regime dos outros
        let v = VendasPorComprador { empresas: 300.0, sem_credito: 100.0, desconhecidas: 100.0 };
        assert_eq!(v.faixa(), (0.6, 0.7, 0.8));
        assert_eq!(VendasPorComprador { empresas: 0.0, sem_credito: 50.0, desconhecidas: 50.0 }.faixa(), (0.0, 0.25, 0.5));
        assert_eq!(VendasPorComprador { empresas: 0.0, sem_credito: 0.0, desconhecidas: 10.0 }.faixa(), (0.0, 0.5, 1.0));
        assert_eq!(VendasPorComprador { empresas: 30.0, sem_credito: 10.0, desconhecidas: 0.0 }.faixa(), (0.75, 0.75, 0.75));
        assert_eq!(VendasPorComprador::default().faixa(), (0.0, 0.5, 1.0));
    }

    /// O caso da revisão: Anexo I, RBT12 de R$ 1 milhão, compras de R$ 600.000, tudo vendido a CNPJ.
    #[test]
    fn cnpj_sem_regime_pede_para_confirmar() {
        let e = EmpresaCalculadora { chave: "x".into(), nome: "Atacado".into(), anexo: "I".into(), rbt12: Some(1_000_000.0), compras: Some(600_000.0), vendas: vec![nota("2026-11-05", "12345678000190", "Mercado Sol ME", 1_000_000.0)], ..Default::default() };
        let l = calcular_carteira(std::slice::from_ref(&e), hoje(), Parametros::default()).itens.remove(0);
        let d = l.decisao.unwrap();
        assert_eq!((d.indicacao.as_str(), d.b2b_minima, d.b2b_maxima), ("confirmar_vendas", 0.0, 1.0));
        assert_eq!((d.economia_semestre, d.credito_minimo_semestre, d.credito_maximo_semestre), (-14_451.25, 0.0, 45_951.25));
        assert_eq!(l.a_confirmar, 1_000_000.0);
        // 14.451,25 ÷ 45.951,25 = 31,4%: abaixo disso, o crédito não cobre o custo
        assert!(d.passos.iter().any(|p| p.contains("31,4%")), "{:?}", d.passos);
        // e a simulação também não promete o crédito
        assert_eq!(l.simulacao.unwrap().indicacao, "confirmar_vendas");
        // 70% dos compradores são do Simples: ficar no DAS
        let com = |parte| {
            let e = EmpresaCalculadora { parte_com_credito: Some(parte), ..e.clone() };
            calcular_carteira(&[e], hoje(), Parametros::default()).itens.remove(0)
        };
        let l = com(0.3);
        assert_eq!(l.vendas, VendasPorComprador { empresas: 300_000.0, sem_credito: 700_000.0, desconhecidas: 0.0 });
        assert_eq!(l.a_confirmar, 1_000_000.0);
        let d = l.decisao.unwrap();
        assert_eq!((d.indicacao.as_str(), d.credito_extra_semestre), ("ficar_no_das", 13_785.38));
        assert_eq!(com(1.0).decisao.unwrap().indicacao, "avaliar_com_clientes");
    }

    #[test]
    fn janelas_do_calendario() {
        let d = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let j = proxima_janela(d("2026-12-25"));
        assert_eq!((j.abre.as_str(), j.fecha.as_str(), j.situacao.as_str(), j.dias), ("2027-03-01", "2027-03-31", "antes", 66));
        assert_eq!(j.descricao, "julho a dezembro de 2027");
        let j = proxima_janela(d("2027-03-31"));
        assert_eq!((j.situacao.as_str(), j.dias), ("aberta", 1));
        let j = proxima_janela(d("2027-04-01"));
        assert_eq!((j.abre.as_str(), j.fecha.as_str(), j.efeito_de.as_str()), ("2027-09-01", "2027-09-30", "2028-01-01"));
        // 2026: setembro estendido até 30/10
        let j = proxima_janela(d("2026-10-15"));
        assert_eq!((j.fecha.as_str(), j.situacao.as_str()), ("2026-10-30", "aberta"));
    }

    #[test]
    fn decisao_estavel_e_decisao_que_depende_das_vendas() {
        let janela = proxima_janela(chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
        let sim = |b2b: f64, compras: f64| simular(&ins("I", 1_000_000.0, compras, b2b)).unwrap();
        // muitas compras com crédito: por fora vale em qualquer parte de vendas
        let v = VendasPorComprador { empresas: 500_000.0, sem_credito: 300_000.0, desconhecidas: 200_000.0 };
        let (a, b, c) = v.faixa();
        let d = decidir(&v, &sim(a, 900_000.0), &sim(b, 900_000.0), &sim(c, 900_000.0), &janela);
        assert_eq!(d.indicacao, "optar_por_fora");
        assert!(d.economia_semestre > 0.0);
        let s = sim(b, 900_000.0);
        assert!((d.economia_semestre - (-s.custo_extra / 2.0)).abs() < 0.01);
        // a indicação muda dentro da faixa: confirmar com o cliente
        let v = VendasPorComprador { empresas: 0.0, sem_credito: 0.0, desconhecidas: 1_000_000.0 };
        let (a, b, c) = v.faixa();
        let (sa, sb, sc) = (sim(a, 200_000.0), sim(b, 200_000.0), sim(c, 200_000.0));
        if sa.indicacao != sc.indicacao {
            let d = decidir(&v, &sa, &sb, &sc, &janela);
            assert_eq!(d.indicacao, "confirmar_vendas");
            assert!(d.passos.iter().any(|p| p.contains("muda dentro da faixa")));
        } else {
            panic!("o caso de teste devia mudar de indicação entre 0% e 100% de vendas a empresas");
        }
    }
    fn nota(data: &str, doc: &str, nome: &str, valor: f64) -> Nota {
        Nota { data: Some(data.into()), documento: (!doc.is_empty()).then(|| doc.into()), nome: (!nome.is_empty()).then(|| nome.into()), valor }
    }

    fn hoje() -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
    }

    #[test]
    fn calculadora_le_as_notas_de_12_meses() {
        // 14 meses de notas (out/2025 a nov/2026): as duas mais antigas ficam de fora
        let mut vendas = Vec::new();
        for k in 0..14 {
            let mes = crate::util::somar_meses("2025-10", k).unwrap();
            vendas.push(nota(&format!("{mes}-10"), "12.345.678/0001-90", "Cliente Empresa S.A.", 30_000.0));
            vendas.push(nota(&format!("{mes}-15"), "123.456.789-00", "Fulano", 20_000.0));
            vendas.push(nota(&format!("{mes}-20"), "", "Restaurante Sabor", 10_000.0));
        }
        let compras = vec![nota("2026-03-01", "98.765.432/0001-10", "Fornecedor", 120_000.0), nota("2025-10-01", "", "Antiga", 99_999.0)];
        let e = EmpresaCalculadora { chave: "1".into(), nome: "Loja".into(), anexo: "I".into(), vendas, notas_compra: compras, ..Default::default() };
        let c = calcular_carteira(&[e], hoje(), Parametros::default());
        let l = &c.itens[0];
        assert_eq!((l.de.as_deref(), l.ate.as_deref(), l.meses, l.notas), (Some("2025-12"), Some("2026-11"), 12, 36));
        assert_eq!(l.vendas, VendasPorComprador { empresas: 360_000.0, sem_credito: 240_000.0, desconhecidas: 120_000.0 });
        assert_eq!(l.a_confirmar, 120_000.0);
        assert_eq!((l.rbt12, l.rbt12_origem.as_str()), (720_000.0, "notas"));
        assert_eq!((l.compras, l.compras_origem.as_str()), (120_000.0, "notas"));
        assert!(l.avisos.iter().any(|a| a.contains("6 nota(s)") && a.contains("12/2025")), "{:?}", l.avisos);
        let d = l.decisao.as_ref().unwrap();
        assert_eq!((d.b2b_minima, d.b2b_estimada, d.b2b_maxima), (0.5, 0.5833, 0.6667));
        // a decisão é a mesma de decidir_semestre com os números lidos
        let (d2, s2) = decidir_semestre("Loja", "I", 720_000.0, 120_000.0, &l.vendas, Parametros::default(), &c.janela).unwrap();
        assert_eq!(d, &d2);
        assert_eq!(l.simulacao.as_ref().unwrap(), &s2);
        assert_eq!(c.janela.abre, "2027-03-01");
        assert_eq!(c.totais.clientes_simples, 1);
    }

    #[test]
    fn calculadora_anualiza_poucos_meses_e_respeita_o_informado() {
        let vendas = vec![nota("2026-10-05", "12345678000190", "", 50_000.0), nota("2026-11-05", "12345678000190", "", 50_000.0)];
        let compras = vec![nota("2026-11-01", "", "Fornecedor", 10_000.0)];
        let base = EmpresaCalculadora { chave: "x".into(), nome: "Nova".into(), anexo: "III".into(), vendas, notas_compra: compras, ..Default::default() };
        let c = calcular_carteira(std::slice::from_ref(&base), hoje(), Parametros::default());
        let l = &c.itens[0];
        assert_eq!((l.meses, l.rbt12, l.rbt12_origem.as_str()), (2, 600_000.0, "notas_anualizado"));
        assert_eq!((l.compras, l.compras_origem.as_str()), (60_000.0, "notas_anualizado"));
        assert!(l.avisos.iter().any(|a| a.contains("anualizada")));
        // RBT12 e compras informados valem sobre as notas
        let e = EmpresaCalculadora { rbt12: Some(900_000.0), compras: Some(0.0), ..base };
        let l = calcular_carteira(&[e], hoje(), Parametros::default()).itens.remove(0);
        assert_eq!((l.rbt12, l.rbt12_origem.as_str(), l.compras, l.compras_origem.as_str()), (900_000.0, "informado", 0.0, "informado"));
        assert_eq!(l.vendas.desconhecidas, 100_000.0);
    }

    #[test]
    fn calculadora_com_totais_digitados_ordem_e_motivos() {
        let digitada = |nome: &str, anexo: &str, emp: f64, pf: f64, compras: f64| EmpresaCalculadora {
            chave: nome.into(),
            nome: nome.into(),
            anexo: anexo.into(),
            compras: Some(compras),
            vendas_por_comprador: Some(VendasPorComprador { empresas: emp, sem_credito: pf, desconhecidas: 0.0 }),
            ..Default::default()
        };
        let empresas = vec![
            digitada("Serviço PF", "III", 0.0, 600_000.0, 0.0),
            digitada("Indústria com compras", "I", 300_000.0, 300_000.0, 580_000.0),
            digitada("Sem anexo", "", 100.0, 0.0, 0.0),
            EmpresaCalculadora { chave: "v".into(), nome: "Sem vendas".into(), anexo: "I".into(), ..Default::default() },
        ];
        let c = calcular_carteira(&empresas, hoje(), Parametros::default());
        let nomes: Vec<&str> = c.itens.iter().map(|l| l.nome.as_str()).collect();
        assert_eq!(nomes, ["Indústria com compras", "Serviço PF", "Sem anexo", "Sem vendas"]);
        assert_eq!(c.itens[0].decisao.as_ref().unwrap().indicacao, "optar_por_fora");
        assert_eq!((c.itens[0].rbt12, c.itens[0].rbt12_origem.as_str()), (600_000.0, "digitado"));
        assert_eq!(c.itens[1].decisao.as_ref().unwrap().indicacao, "ficar_no_das");
        assert!(c.itens[2].motivo.as_deref().unwrap().contains("anexo"));
        assert!(c.itens[3].motivo.as_deref().unwrap().contains("Sem vendas"));
        assert!(c.itens[3].avisos.iter().any(|a| a.contains("Sem compras")));
        let t = &c.totais;
        assert_eq!((t.clientes_simples, t.optar_por_fora, t.ficar_no_das, t.sem_dados), (4, 1, 1, 2));
        assert_eq!(t.economia_semestre, c.itens[0].decisao.as_ref().unwrap().economia_semestre);
    }

    #[test]
    fn calculadora_ignora_data_invalida_na_janela() {
        let vendas = vec![nota("2026-11-05", "12345678000190", "", 100.0), Nota { data: Some("ontem".into()), valor: 50.0, ..Default::default() }];
        let e = EmpresaCalculadora { chave: "d".into(), nome: "D".into(), anexo: "I".into(), rbt12: Some(150.0), vendas, ..Default::default() };
        let l = calcular_carteira(&[e], hoje(), Parametros::default()).itens.remove(0);
        // a nota sem data válida entra (sem janela) e não conta como mês
        assert_eq!((l.notas, l.meses), (2, 1));
        assert_eq!(l.vendas.desconhecidas, 150.0);
    }
}
