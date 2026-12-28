//! Simples Nacional × Lucro Presumido: quanto cada regime teria custado nos últimos 12 meses
//! fechados do cliente, tributo por tributo.
//!
//! Aqui não há fórmula de imposto: o DAS vem de [`crate::simples`] (com as receitas separadas de
//! [`crate::segregacao`] quando há notas) e IRPJ, CSLL, PIS/Cofins e CBS vêm de
//! [`crate::presumido`]. Este módulo junta os meses e põe do lado do Presumido o que o DAS já
//! inclui: a contribuição patronal sobre a folha, o ISS, o ICMS e o IPI.
//!
//! O que não está nos lançamentos o escritório informa ([`Informado`]). Faltando um dado, não há
//! vencedor: a tela diz o que falta e quanto a diferença teria de ser para virar. Regras 47 a 50 de
//! docs/piloto/regras-para-validar.md, a confirmar por um contador.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::presumido::{self, Atividade, Bloco, Linha, Mes, Parte, e_imposto, p, paga_iss, por_mes, r, vezes};
use crate::reforma::Parametros;
use crate::segregacao::{self, VendaItem};
use crate::simples::{self, COFINS, EstimativaDas, FolhaDas, ICMS, IPI, ISS, InsumosDas, PIS, e_devolucao_de_venda, e_folha, janela_12m, mes_br, partilha};
use crate::transicao::{ULTIMA_COMPETENCIA, mes_extenso, primeira_cbs};
use crate::util::{normalizar_texto, parse_competencia, parse_data, somar_meses};

/// Contribuição patronal: 20% sobre salários e pró-labore (Lei 8.212/1991, art. 22).
const PATRONAL: i64 = 2_000;
/// Diferença menor que isto do regime mais barato não decide: é o tamanho do erro da estimativa.
const MARGEM: i64 = 1_000;
/// Com menos meses que isto a comparação não representa o ano.
const MINIMO_DE_MESES: usize = 6;
const CPP: usize = 4;
/// Faixa em que o ICMS e o ISS saem do DAS (receita acima de R$ 3,6 milhões).
const FAIXA_SEM_ICMS_ISS: usize = 6;

/// O que o escritório informa para a comparação. `None` = não informado, que é diferente de zero.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Informado {
    /// Anexo em que a empresa cairia; só para quem hoje não está no Simples.
    pub anexo: Option<String>,
    pub fator_r: bool,
    /// ISS sobre a receita de serviços, em centésimos de ponto.
    pub iss_pontos: Option<i64>,
    /// ICMS efetivo sobre a receita de vendas e fretes, já com os créditos.
    pub icms_pontos: Option<i64>,
    pub ipi_pontos: Option<i64>,
    /// RAT já com o FAP.
    pub rat_pontos: Option<i64>,
    pub terceiros_pontos: Option<i64>,
    /// Média do mês; no lugar do que está nos lançamentos.
    pub salarios_mes_centavos: Option<i64>,
    pub pro_labore_mes_centavos: Option<i64>,
    /// Algum destes valores é suposição: a comparação fica a confirmar.
    pub suposicao: bool,
}

impl Informado {
    pub fn validar(&self) -> Result<(), String> {
        if self.anexo.as_deref().is_some_and(|a| simples::tabela(a).is_none()) {
            return Err("anexo deve ser I, II, III, IV ou V".into());
        }
        for (nome, v, max) in [
            ("ISS", self.iss_pontos, 500),
            ("ICMS", self.icms_pontos, 3_000),
            ("IPI", self.ipi_pontos, 10_000),
            ("RAT", self.rat_pontos, 600),
            ("terceiros", self.terceiros_pontos, 1_000),
        ] {
            if v.is_some_and(|v| !(0..=max).contains(&v)) {
                return Err(format!("{nome} deve ficar entre 0% e {}", p(max)));
            }
        }
        if [self.salarios_mes_centavos, self.pro_labore_mes_centavos].into_iter().flatten().any(|v| !(0..=10_000_000_000).contains(&v)) {
            return Err("a folha do mês deve ficar entre zero e R$ 100 milhões".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Insumos<'a> {
    pub competencia: &'a str,
    /// AAAA-MM-DD.
    pub hoje: &'a str,
    pub regime: Option<&'a str>,
    /// Anexo e fator R do cadastro: valem para quem está no Simples.
    pub anexo: Option<&'a str>,
    pub fator_r: bool,
    pub cnae: Option<&'a str>,
    pub atividades: &'a [Parte],
    pub informado: &'a Informado,
    /// Totais por categoria de [`primeiro_mes_lido`] até a competência.
    pub linhas: &'a [Linha],
    /// Vendas das notas por mês, para separar o que já foi recolhido antes. Vazio = sem notas.
    pub itens: &'a BTreeMap<String, Vec<VendaItem>>,
    pub primeiro_mes: Option<&'a str>,
    pub parametros: Parametros,
}

/// Desde quando os lançamentos são precisos: a janela, os 12 meses antes dela e uma folga para
/// quando os últimos meses não têm lançamento.
pub fn primeiro_mes_lido(competencia: &str) -> Result<String, String> {
    parse_competencia(competencia).and_then(|_| somar_meses(competencia, -36)).ok_or_else(|| "competência inválida; use AAAA-MM".into())
}

/// Um tributo nos dois regimes. `None` = falta dado para calcular.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinhaTributo {
    pub tributo: String,
    pub simples_centavos: Option<i64>,
    pub presumido_centavos: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Falta {
    /// anexo | atividade | folha | rat | terceiros | iss | icms | ipi
    pub campo: &'static str,
    pub texto: String,
}

/// Os mesmos meses com a CBS no lugar do PIS e da Cofins.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComCbs {
    pub simples_centavos: i64,
    pub presumido_centavos: i64,
    /// Presumido − Simples.
    pub diferenca_centavos: i64,
    pub frase: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Comparacao {
    pub de: String,
    pub ate: String,
    pub meses: Vec<String>,
    /// "dezembro de 2025 a novembro de 2026 (12 meses)".
    pub janela: String,
    pub receita_centavos: i64,
    /// simples | presumido | a_confirmar | falta_informar | sem_simples
    pub situacao: &'static str,
    pub conclusao: String,
    /// Por que ficou a confirmar.
    pub motivos: Vec<String>,
    pub faltam: Vec<Falta>,
    /// O que teria de mudar para o resultado virar.
    pub virada: Vec<String>,
    pub linhas: Vec<LinhaTributo>,
    /// `None` enquanto falta dado daquele lado.
    pub simples_centavos: Option<i64>,
    pub presumido_centavos: Option<i64>,
    /// Presumido − Simples: positivo = o Simples custa menos.
    pub diferenca_centavos: Option<i64>,
    pub com_cbs: Option<ComCbs>,
    pub blocos: Vec<Bloco>,
    pub premissas: Vec<String>,
    pub nao_entra: Vec<String>,
    pub avisos: Vec<String>,
}

/// Quando dá para trocar de regime.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Opcao {
    /// Último dia para agir (AAAA-MM-DD).
    pub ate: String,
    /// Ano em que a troca vale.
    pub vale_em: i32,
    pub texto: String,
}

/// O que veio dos lançamentos, para o formulário mostrar.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Achados {
    pub salarios_mes_centavos: Option<i64>,
    pub pro_labore_mes_centavos: Option<i64>,
    pub contas_da_folha: Vec<String>,
    pub iss_centavos: Option<i64>,
    pub icms_centavos: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Painel {
    pub no_simples: bool,
    pub opcoes: &'static [Atividade],
    pub atividades: Vec<Parte>,
    pub informado: Informado,
    pub achados: Achados,
    /// Campos que esta empresa precisa: iss, icms, ipi.
    pub campos: Vec<&'static str>,
    pub comparacao: Comparacao,
    pub opcao: Opcao,
}

/// A próxima data para trocar de regime. O calendário é do CGSN e pode mudar.
pub fn proxima_opcao(hoje: chrono::NaiveDate, no_simples: bool) -> Opcao {
    use chrono::{Datelike, NaiveDate};
    let ano = hoje.year();
    if no_simples {
        return Opcao {
            ate: format!("{ano}-12-31"),
            vale_em: ano + 1,
            texto: format!(
                "A escolha do regime vale para o ano inteiro. Para sair do Simples em {}, a exclusão por opção é comunicada até 31/12/{ano}; depois disso, só vale em {}. O Lucro Presumido se confirma no pagamento do IRPJ do 1º trimestre, até o fim de abril.",
                ano + 1,
                ano + 2
            ),
        };
    }
    // em 2026 o prazo foi até 15/10 (Resolução CGSN 194/2026)
    let fim = |a: i32| if a == 2026 { NaiveDate::from_ymd_opt(a, 10, 15) } else { NaiveDate::from_ymd_opt(a, 9, 30) }.expect("data fixa válida");
    let a = if hoje <= fim(ano) { ano } else { ano + 1 };
    let passou = if a > ano { format!(" Para {a}, o prazo acabou em {}.", fim(ano).format("%d/%m/%Y")) } else { String::new() };
    Opcao {
        ate: fim(a).to_string(),
        vale_em: a + 1,
        texto: format!("A escolha do regime vale para o ano inteiro. O pedido para entrar no Simples em {} vai de 1º/09/{a} a {}.{passou}", a + 1, fim(a).format("%d/%m/%Y")),
    }
}

fn no_simples(regime: Option<&str>) -> bool {
    matches!(regime, None | Some("simples_nacional"))
}

fn soma<'a>(linhas: &'a [Linha], quais: impl Fn(&Linha) -> bool + 'a) -> impl Fn(&str, &str) -> Vec<(String, i64)> + 'a {
    move |de, ate| {
        let mut m: BTreeMap<String, i64> = BTreeMap::new();
        for l in linhas.iter().filter(|l| l.mes.as_str() >= de && l.mes.as_str() <= ate && quais(l)) {
            *m.entry(l.mes.clone()).or_default() += l.centavos;
        }
        m.into_iter().collect()
    }
}

/// Folha dos lançamentos, no que a contribuição patronal usa.
#[derive(Default)]
struct Folha {
    salarios: i64,
    pro_labore: i64,
    /// (é pró-labore, conta)
    contas: BTreeSet<(bool, String)>,
    meses: BTreeSet<String>,
}

/// A conta é de pró-labore (`true`) ou de salários (`false`)? `None`: FGTS, INSS e encargos, que
/// não são base da contribuição, e o que não é folha.
fn e_pro_labore(categoria: &str) -> Option<bool> {
    let n = normalizar_texto(categoria);
    (e_folha(categoria) && !["fgts", "inss", "encargo"].iter().any(|k| n.contains(k))).then(|| n.contains("pro labore") || n.contains("prolabore"))
}

fn folha_lancada(linhas: &[Linha], de: &str, ate: &str) -> Folha {
    let mut f = Folha::default();
    for l in linhas.iter().filter(|l| l.tipo == "despesa" && l.mes.as_str() >= de && l.mes.as_str() <= ate) {
        let Some(pro) = e_pro_labore(&l.categoria) else { continue };
        if pro { f.pro_labore += l.centavos } else { f.salarios += l.centavos }
        f.contas.insert((pro, l.categoria.clone()));
        f.meses.insert(l.mes.clone());
    }
    f
}

/// O DAS dos meses, por tributo, na ordem de [`simples::TRIBUTOS`].
#[derive(Default)]
struct Das {
    por_tributo: [i64; 8],
    passos: Vec<String>,
    /// Receita que sai do PIS e da Cofins também no Presumido (já recolhidos na indústria, exportação).
    sem_pis: BTreeMap<String, i64>,
    /// Meses com ICMS e ISS fora do DAS.
    acima_do_sublimite: Vec<String>,
    anexos: BTreeSet<String>,
    separado: bool,
    nao_separados: Vec<String>,
    fora_do_fator_r: usize,
    com_fator_r: usize,
    rbt12_proporcional: usize,
}

impl Das {
    fn total(&self) -> i64 {
        self.por_tributo.iter().sum()
    }
}

struct Contexto<'a> {
    i: &'a Insumos<'a>,
    anexo: &'a str,
    fator_r: bool,
}

impl Contexto<'_> {
    fn estimar(&self, comp: &str) -> Result<EstimativaDas, String> {
        let (de, ate) = janela_12m(comp).ok_or("competência inválida; use AAAA-MM")?;
        let linhas = self.i.linhas;
        let receitas = soma(linhas, |l| l.tipo == "receita" && l.grupo == "receita_bruta");
        let devolucoes = soma(linhas, |l| l.tipo == "despesa" && l.grupo == "deducoes" && e_devolucao_de_venda(&l.categoria));
        let no_mes = |v: Vec<(String, i64)>| v.first().map_or(0, |(_, c)| *c);
        // as linhas começam bem antes da janela: bastam para saber se a empresa já vendia
        let primeira = receitas("", comp).first().map(|(m, _)| m.clone());
        let folha = self.fator_r.then(|| {
            // o que o escritório informa troca só a conta dele; o resto da folha lançada continua
            let (salarios, pro_labore) = (self.i.informado.salarios_mes_centavos, self.i.informado.pro_labore_mes_centavos);
            let trocada = |c: &str| e_pro_labore(c).is_some_and(|pro| if pro { pro_labore.is_some() } else { salarios.is_some() });
            let lancadas = linhas.iter().filter(|l| l.tipo == "despesa" && !trocada(&l.categoria)).map(|l| (l.mes.as_str(), l.categoria.as_str(), l.centavos));
            // nos 12 meses ou, em início de atividade, nos meses com receita, que são os da média; e no próprio mês
            let mut meses: Vec<String> = if primeira.as_deref().is_some_and(|p| p <= de.as_str()) {
                (0..12).filter_map(|k| somar_meses(&de, k)).collect()
            } else {
                receitas(&de, &ate).into_iter().map(|(m, _)| m).collect()
            };
            meses.push(comp.to_string());
            let informadas = [(salarios, "Salários (informado)"), (pro_labore, "Pró-labore (informado)")];
            let informadas = informadas.iter().flat_map(|(v, nome)| meses.iter().filter_map(move |m| v.map(|c| (m.as_str(), *nome, c))));
            FolhaDas::somar(comp, lancadas.chain(informadas))
        });
        simples::calcular(&InsumosDas {
            competencia: comp,
            anexo: Some(self.anexo),
            regime: Some("simples_nacional"),
            receitas_12m_c: &receitas(&de, &ate),
            receita_mes_c: no_mes(receitas(comp, comp)),
            devolucoes_12m_c: &devolucoes(&de, &ate),
            devolucao_mes_c: no_mes(devolucoes(comp, comp)),
            primeira_receita: primeira.as_deref(),
            folha,
        })
        .map_err(|e| format!("{}: {e}", mes_extenso(comp)))
    }

    /// `com_cbs` = os mesmos meses pela regra de separação de depois da virada.
    fn das(&self, meses: &[String], com_cbs: bool) -> Result<Das, String> {
        let mut d = Das::default();
        for m in meses {
            let mut e = self.estimar(m)?;
            if e.meses_base < 12 {
                d.rbt12_proporcional += 1;
            }
            if e.fator_r.is_some() {
                d.com_fator_r += 1;
                d.fora_do_fator_r += usize::from(e.anexo_aplicado == "V");
            }
            if e.faixa == FAIXA_SEM_ICMS_ISS {
                d.acima_do_sublimite.push(m.clone());
            }
            if com_cbs {
                e.competencia = primeira_cbs();
            }
            let cheio = (e.das_estimado * 100.0).round() as i64;
            let receita = (e.receita_mes * 100.0).round() as i64;
            let conta = format!("{}: {} × {} (Anexo {}, receita de 12 meses {})", mes_br(m), r(receita), simples::pct(e.aliquota_efetiva, 4), e.anexo_aplicado, simples::brl(e.rbt12));
            // o ISS retido continua sendo custo da empresa nos dois regimes: não sai da comparação
            let itens: Vec<VendaItem> = self.i.itens.get(m).into_iter().flatten().map(|x| VendaItem { iss_retido: false, ..x.clone() }).collect();
            let separacao = (!itens.is_empty())
                .then(|| segregacao::separar(&segregacao::Insumos { estimativa: &e, itens: &itens, cnae: self.i.cnae, das_lancado_centavos: None, das_sem_mes_centavos: None }));
            // com base diferente da receita lançada, os dois regimes deixariam de ter a mesma receita
            let separacao = match separacao {
                Some(s) if s.receita_centavos != receita => {
                    d.nao_separados.push(m.clone());
                    None
                }
                s => s,
            };
            match separacao {
                Some(s) => {
                    for c in &s.classes {
                        let mut pesos = partilha(&c.anexo, e.faixa, c.aliquota_efetiva).ok_or("anexo inválido")?;
                        for (k, t) in simples::TRIBUTOS.iter().enumerate() {
                            if c.fora.iter().any(|f| f.tributo == *t) {
                                pesos[k] = 0.0;
                            }
                        }
                        self.somar(&mut d, c.das_centavos, &pesos);
                        d.anexos.insert(c.anexo.clone());
                        if c.fora.iter().any(|f| f.tributo == simples::TRIBUTOS[PIS]) {
                            *d.sem_pis.entry(m.clone()).or_default() += c.receita_centavos;
                        }
                    }
                    d.separado |= s.fora_centavos > 0;
                    d.passos.push(if s.fora_centavos > 0 {
                        format!("{conta}; menos {} já recolhidos antes (veja o DAS separado) = {}.", r(s.fora_centavos), r(s.separado_centavos))
                    } else {
                        format!("{conta} = {}.", r(s.separado_centavos))
                    });
                }
                None => {
                    let pesos = partilha(&e.anexo_aplicado, e.faixa, e.aliquota_efetiva).ok_or("anexo inválido")?;
                    self.somar(&mut d, cheio, &pesos);
                    d.anexos.insert(e.anexo_aplicado.clone());
                    d.passos.push(format!("{conta} = {}.", r(cheio)));
                }
            }
        }
        Ok(d)
    }

    fn somar(&self, d: &mut Das, centavos: i64, pesos: &[f64; 8]) {
        for (k, c) in segregacao::repartir(centavos, pesos).into_iter().enumerate() {
            d.por_tributo[k] += c;
        }
    }
}

/// IRPJ, CSLL e PIS/Cofins (ou CBS) dos meses da janela.
#[derive(Default)]
struct Federais {
    irpj: i64,
    csll: i64,
    /// Por mês; `None` = o motor não estima.
    consumo: BTreeMap<String, Option<i64>>,
    /// Quanto o adicional do IRPJ pode estar a menos por causa de trimestre incompleto.
    adicional_a_menos: i64,
    passos: Vec<String>,
    avisos: Vec<String>,
}

/// Soma os trimestres da janela. O trimestre que começa antes dela entra pela diferença: a conta
/// até o fim menos a conta até o mês anterior.
fn federais(i: &Insumos, meses: &[String]) -> Result<Federais, String> {
    let (Some(ini), Some(fim)) = (meses.first(), meses.last()) else { return Err("sem meses para comparar".into()) };
    let ate = |comp: &str| {
        presumido::calcular(&presumido::Insumos {
            competencia: comp,
            regime: Some("lucro_presumido"),
            atividades: i.atividades,
            linhas: i.linhas,
            primeiro_mes: i.primeiro_mes,
            hoje: i.hoje,
            parametros: i.parametros,
        })
    };
    // com 12 meses e o primeiro trimestre inteiro na base, o que falta numa ponta sobra na outra
    let do_tri = |m: &str| parse_competencia(m).and_then(|(_, k)| somar_meses(m, -((k as i32 - 1) % 3)));
    let tem = |m: &str| i.primeiro_mes.is_some_and(|p| p <= m);
    let fecha = meses.len() == 12 && do_tri(ini).is_some_and(|q| tem(&q));
    let mut f = Federais::default();
    let mut m = ini.clone();
    while m <= *fim {
        let inicio = do_tri(&m).ok_or("competência inválida")?;
        let ultimo = somar_meses(&inicio, 2).unwrap_or_default().min(fim.clone());
        let e = ate(&ultimo)?;
        let (mut irpj, mut csll) = (e.irpj.total_centavos, e.csll.total_centavos);
        let mut conta = format!("{} ({}): IRPJ {} (base {}) e CSLL {} (base {})", e.trimestre, e.periodo, r(irpj), r(e.irpj.base_centavos), r(csll), r(e.csll.base_centavos));
        let anterior = somar_meses(&m, -1).unwrap_or_default();
        if inicio < m && tem(&anterior) {
            let a = ate(&anterior)?;
            irpj -= a.irpj.total_centavos;
            csll -= a.csll.total_centavos;
            conta += &format!("; menos o que já era devido até {}: {} e {}. Entram {} e {}", mes_extenso(&anterior), r(a.irpj.total_centavos), r(a.csll.total_centavos), r(irpj), r(csll));
        }
        let com_dado = (0..3).filter_map(|x| somar_meses(&inicio, x)).filter(|x| *x <= ultimo && tem(x)).count() as i64;
        if com_dado < 3 && !fecha {
            f.adicional_a_menos += presumido::adicional(e.irpj.base_centavos, com_dado) - e.irpj.adicional_centavos;
        }
        f.irpj += irpj;
        f.csll += csll;
        f.passos.push(conta + ".");
        f.consumo.extend(e.meses.iter().filter(|x| x.competencia >= *ini).map(|x| (x.competencia.clone(), x.centavos)));
        if ultimo == *fim {
            f.avisos.extend(e.avisos.into_iter().skip(usize::from(!e.completo)));
        }
        m = somar_meses(&ultimo, 1).ok_or("competência inválida")?;
    }
    Ok(f)
}

/// ISS, ICMS ou IPI fora do DAS: o valor de cada mês, a base e de onde veio.
struct Local {
    por_mes: BTreeMap<String, i64>,
    base: i64,
    pontos: Option<i64>,
    passo: String,
}

/// Compara os regimes. Sempre devolve o que dá para mostrar; o que falta vem em `faltam`.
pub fn painel(i: &Insumos) -> Result<Painel, String> {
    parse_competencia(i.competencia).ok_or("competência inválida; use AAAA-MM")?;
    let hoje = parse_data(i.hoje).ok_or("data de hoje inválida")?;
    i.informado.validar()?;
    presumido::validar(i.atividades)?;
    let inf = i.informado;
    let esta_no_simples = no_simples(i.regime);

    // ── janela: até 12 meses, todos terminados e com dado ──
    let terminado = i.hoje.get(..7).and_then(|h| somar_meses(h, -1)).unwrap_or_default();
    let limite = i.competencia.min(terminado.as_str());
    let sem_dado = || "não há mês terminado com lançamentos para comparar".to_string();
    let fim = i.linhas.iter().map(|l| l.mes.as_str()).filter(|m| *m <= limite).max().ok_or_else(sem_dado)?;
    let ini = somar_meses(fim, -11).unwrap_or_default().max(i.primeiro_mes.unwrap_or(fim).to_string());
    let meses: Vec<String> = (0..12).filter_map(|k| somar_meses(&ini, k)).filter(|m| m.as_str() <= fim).collect();
    if meses.is_empty() {
        return Err(sem_dado());
    }
    let n = meses.len();
    let dados: BTreeMap<&str, Mes> = por_mes(i.linhas);
    let liquida = |m: &String| dados.get(m.as_str()).map_or(0, Mes::liquida);
    let receita: i64 = meses.iter().map(liquida).sum();
    let janela = if n == 1 { format!("{} (1 mês)", mes_extenso(fim)) } else { format!("{} a {} ({n} meses)", mes_extenso(&ini), mes_extenso(fim)) };
    let nos_meses = if n == 1 { "no mês".to_string() } else { format!("nos {n} meses") };

    let mut faltam: Vec<Falta> = Vec::new();
    let mut motivos: Vec<String> = Vec::new();
    let mut avisos: Vec<String> = Vec::new();
    let mut blocos: Vec<Bloco> = Vec::new();

    // ── folha ──
    let folha = folha_lancada(i.linhas, &ini, fim);
    let media = |v: i64| (v + n as i64 / 2) / n as i64;
    // o que não está nos lançamentos falta: não vira zero
    let achado = |v: i64| (v > 0).then_some(v);
    let salarios = inf.salarios_mes_centavos.map(|v| v * n as i64).or(achado(folha.salarios));
    let pro_labore = inf.pro_labore_mes_centavos.map(|v| v * n as i64).or(achado(folha.pro_labore));
    let folha_informada = inf.salarios_mes_centavos.is_some() || inf.pro_labore_mes_centavos.is_some();
    if salarios.is_none() || pro_labore.is_none() {
        let texto = match (salarios, pro_labore) {
            (None, Some(_)) => "salários por mês (não achamos nos lançamentos; se não há, informe 0)",
            (Some(_), None) => "pró-labore por mês (não achamos nos lançamentos; se não há, informe 0)",
            _ => "salários e pró-labore por mês (não achamos nos lançamentos)",
        };
        faltam.push(Falta { campo: "folha", texto: texto.into() });
    } else if !folha_informada && folha.meses.len() < n {
        avisos.push(format!("Há folha lançada em só {} dos {n} meses: confira ou informe a média do mês.", folha.meses.len()));
    }
    let (sal, pro) = (salarios.unwrap_or(0), pro_labore.unwrap_or(0));
    let precisa_encargos = sal > 0 || salarios.is_none();
    if precisa_encargos && inf.rat_pontos.is_none() {
        faltam.push(Falta { campo: "rat", texto: "RAT da empresa, já com o FAP".into() });
    }
    if precisa_encargos && inf.terceiros_pontos.is_none() {
        faltam.push(Falta { campo: "terceiros", texto: "contribuição a terceiros (Sistema S, salário-educação, Incra)".into() });
    }
    let (rat, terceiros) = (inf.rat_pontos.unwrap_or(0), inf.terceiros_pontos.unwrap_or(0));
    let patronal = vezes(sal, PATRONAL) + vezes(pro, PATRONAL);
    let cpp_presumido = patronal + vezes(sal, rat) + vezes(sal, terceiros);

    // ── Simples ──
    let anexo = if esta_no_simples { i.anexo } else { inf.anexo.as_deref() };
    let fator_r = if esta_no_simples { i.fator_r } else { inf.fator_r };
    let mut sem_simples = None;
    let mut das = None;
    let mut das_cbs = None;
    if let Some(a) = anexo {
        let c = Contexto { i, anexo: a, fator_r };
        match c.das(&meses, false).and_then(|d| Ok((d, c.das(&meses, true)?))) {
            Ok((d, outro)) => {
                das = Some(d);
                das_cbs = Some(outro);
            }
            Err(e) => sem_simples = Some(e),
        }
    } else {
        faltam.insert(0, Falta { campo: "anexo", texto: "anexo do Simples Nacional".into() });
    }
    let vazio = Das::default();
    let d = das.as_ref().unwrap_or(&vazio);
    let anexo_iv = d.anexos.contains("IV");

    // ── ISS, ICMS e IPI fora do DAS ──
    if i.atividades.is_empty() {
        faltam.insert(faltam.len().min(1), Falta { campo: "atividade", texto: "atividade da empresa no Lucro Presumido".into() });
    }
    let tem_servico = i.atividades.iter().any(|x| paga_iss(&x.atividade));
    let tem_mercadoria = i.atividades.iter().any(|x| !paga_iss(&x.atividade));
    let parte_de = |m: &String, servico: bool| -> i64 {
        presumido::repartir(liquida(m), i.atividades).into_iter().zip(i.atividades).filter(|(_, x)| paga_iss(&x.atividade) == servico).map(|(c, _)| c).sum()
    };
    let mut campos: Vec<&'static str> = Vec::new();
    // o imposto lançado só vale para quem já paga por fora do DAS
    let lancado = |sigla: &'static [&'static str]| -> BTreeMap<String, i64> {
        if esta_no_simples {
            return BTreeMap::new();
        }
        soma(i.linhas, move |l| l.tipo == "despesa" && e_imposto(&l.categoria, sigla))(&ini, fim).into_iter().collect()
    };
    let (iss_lancado, icms_lancado) = (lancado(&["iss", "issqn"]), lancado(&["icms"]));
    let com_receita: Vec<&String> = meses.iter().filter(|m| liquida(m) > 0).collect();
    let mut local = |campo: &'static str, nome: &'static str, pontos: Option<i64>, do_livro: &BTreeMap<String, i64>, servico: bool| -> Option<Local> {
        campos.push(campo);
        let base: i64 = meses.iter().map(|m| parte_de(m, servico)).sum();
        if let Some(pt) = pontos {
            let por_mes: BTreeMap<String, i64> = meses.iter().map(|m| (m.clone(), vezes(parte_de(m, servico), pt))).collect();
            let total: i64 = por_mes.values().sum();
            return Some(Local { por_mes, base, pontos: Some(pt), passo: format!("{nome}: {} × {} = {} (alíquota informada; conta mês a mês).", r(base), p(pt), r(total)) });
        }
        if !do_livro.is_empty() && com_receita.iter().all(|m| do_livro.contains_key(*m)) {
            let total: i64 = do_livro.values().sum();
            return Some(Local { por_mes: do_livro.clone(), base, pontos: None, passo: format!("{nome}: {} lançados nos meses da conta.", r(total)) });
        }
        let texto = match (campo, do_livro.len()) {
            ("iss", 0) => "ISS sobre os serviços".to_string(),
            ("icms", 0) => "ICMS efetivo sobre as vendas, já com os créditos".into(),
            ("ipi", _) => "IPI efetivo sobre as vendas, já com os créditos".into(),
            (_, k) => format!("{nome} (lançado em só {k} dos {n} meses)"),
        };
        faltam.push(Falta { campo, texto });
        None
    };
    let nenhum = BTreeMap::new();
    let iss = if tem_servico { local("iss", "ISS", inf.iss_pontos, &iss_lancado, true) } else { None };
    let icms = if tem_mercadoria { local("icms", "ICMS", inf.icms_pontos, &icms_lancado, false) } else { None };
    let paga_ipi = tem_mercadoria && d.anexos.contains("II");
    let ipi = if paga_ipi { local("ipi", "IPI", inf.ipi_pontos, &nenhum, false) } else { None };
    let total_de = |l: &Option<Local>| l.as_ref().map_or(0, |l| l.por_mes.values().sum::<i64>());
    let no_sublimite = |l: &Option<Local>| l.as_ref().map_or(0, |l| d.acima_do_sublimite.iter().filter_map(|m| l.por_mes.get(m)).sum::<i64>());

    // ── total do Simples ──
    let falta = |c: &str| faltam.iter().any(|f| f.campo == c);
    let cpp_fora = if anexo_iv { patronal + vezes(sal, rat) } else { 0 };
    let fora_do_das = cpp_fora + no_sublimite(&iss) + no_sublimite(&icms);
    let simples_incompleto = das.is_none() || (anexo_iv && (falta("folha") || falta("rat"))) || (!d.acima_do_sublimite.is_empty() && (falta("iss") || falta("icms")));
    let simples_parcial = d.total() + fora_do_das;
    if das.is_some() {
        let mut passos = d.passos.clone();
        passos.push(format!("DAS {nos_meses}: {}.", r(d.total())));
        if anexo_iv {
            passos.push(format!("Anexo IV: o INSS da empresa fica fora do DAS. {} de 20% sobre {} + {} de RAT = {}.", r(patronal), r(sal + pro), r(vezes(sal, rat)), r(cpp_fora)));
        }
        if !d.acima_do_sublimite.is_empty() {
            passos.push(format!("Em {} meses a receita de 12 meses passou de R$ 3,6 milhões: ICMS e ISS saem do DAS e entram pela mesma conta do Presumido, {}.", d.acima_do_sublimite.len(), r(no_sublimite(&iss) + no_sublimite(&icms))));
        }
        blocos.push(Bloco { titulo: "Simples: o DAS de cada mês".into(), passos });
        if fim >= simples::JANELA_NOVA_DESDE {
            avisos.push(simples::AVISO_TABELA_2026.into());
        }
    }

    // ── total do Presumido ──
    let f = if i.atividades.is_empty() { None } else { Some(federais(i, &meses)?) };
    let combustiveis = i.atividades.iter().any(|x| x.atividade == "combustiveis");
    // o que já foi recolhido na indústria também sai do PIS/Cofins do Presumido
    let sai_do_pis = |m: &String| -> i64 {
        if combustiveis || m.as_str() > ULTIMA_COMPETENCIA { 0 } else { d.sem_pis.get(m).map_or(0, |c| presumido::pis_cofins(liquida(m)) - presumido::pis_cofins((liquida(m) - c).max(0))) }
    };
    let mut consumo = 0;
    let mut consumo_estimado = true;
    if let Some(f) = &f {
        blocos.push(Bloco { titulo: "Presumido: IRPJ e CSLL de cada trimestre".into(), passos: f.passos.clone() });
        let mut passos = Vec::new();
        for m in &meses {
            let (v, sai) = (f.consumo.get(m).copied().flatten(), sai_do_pis(m));
            consumo_estimado &= v.is_some();
            consumo += v.unwrap_or(0) - sai;
            let nome = if m.as_str() > ULTIMA_COMPETENCIA { "CBS" } else { "PIS/Cofins" };
            passos.push(match v {
                None => format!("{}: CBS não estimada.", mes_br(m)),
                Some(v) if sai > 0 => format!("{}: {nome} {} − {} da receita que já veio com PIS e Cofins recolhidos = {}.", mes_br(m), r(v), r(sai), r(v - sai)),
                Some(v) => format!("{}: {nome} {}.", mes_br(m), r(v)),
            });
        }
        blocos.push(Bloco { titulo: "Presumido: PIS/Cofins ou CBS de cada mês".into(), passos });
        avisos.extend(f.avisos.iter().cloned());
    }
    let (irpj, csll) = f.as_ref().map_or((0, 0), |f| (f.irpj, f.csll));
    if !falta("folha") {
        let informados = [(inf.salarios_mes_centavos, "salários"), (inf.pro_labore_mes_centavos, "pró-labore")].into_iter().filter_map(|(v, nome)| v.map(|_| nome)).collect::<Vec<_>>().join(" e ");
        let contas = folha.contas.iter().filter(|(pro, _)| if *pro { inf.pro_labore_mes_centavos.is_none() } else { inf.salarios_mes_centavos.is_none() }).map(|(_, c)| c.as_str()).collect::<Vec<_>>().join(", ");
        let origem = match (informados.as_str(), contas.as_str()) {
            ("", c) => format!("contas {c}"),
            (i, "") => format!("{i} informados pelo escritório"),
            (i, c) => format!("{i} pelo valor informado; o resto, das contas {c}"),
        };
        let mut passos = vec![
            format!("Salários {nos_meses}: {}. Pró-labore: {}. De onde veio: {origem}.", r(sal), r(pro)),
            format!("INSS da empresa: ({} + {}) × 20% = {}.", r(sal), r(pro), r(patronal)),
        ];
        if sal > 0 {
            for (campo, nome, v) in [("rat", "RAT", rat), ("terceiros", "Terceiros", terceiros)] {
                passos.push(if falta(campo) { format!("{nome}: falta informar.") } else { format!("{nome}: {} × {} = {}. Só sobre salários.", r(sal), p(v), r(vezes(sal, v))) });
            }
        }
        blocos.push(Bloco { titulo: "Presumido: INSS da empresa sobre a folha".into(), passos });
    }
    let passos: Vec<String> = [&iss, &icms, &ipi].into_iter().flatten().map(|l| l.passo.clone()).collect();
    if !passos.is_empty() {
        blocos.push(Bloco { titulo: "Presumido: ISS, ICMS e IPI".into(), passos });
    }
    let locais = total_de(&iss) + total_de(&icms) + total_de(&ipi);
    let presumido_parcial = irpj + csll + consumo + cpp_presumido + locais;
    let presumido_incompleto = !faltam.iter().all(|x| x.campo == "anexo") || f.is_none();

    // ── tributo por tributo ──
    let s = |k: usize| d.por_tributo[k];
    let tem = das.is_some();
    let do_presumido = |v: i64, ok: bool| (f.is_some() && ok).then_some(v);
    let falta_cpp = falta("folha") || falta("rat") || falta("terceiros");
    let mut linhas = vec![
        LinhaTributo { tributo: "IRPJ".into(), simples_centavos: tem.then(|| s(0)), presumido_centavos: do_presumido(irpj, true) },
        LinhaTributo { tributo: "CSLL".into(), simples_centavos: tem.then(|| s(1)), presumido_centavos: do_presumido(csll, true) },
        LinhaTributo {
            tributo: if fim > ULTIMA_COMPETENCIA { "PIS, Cofins e CBS" } else { "PIS e Cofins" }.into(),
            simples_centavos: tem.then(|| s(COFINS) + s(PIS)),
            presumido_centavos: do_presumido(consumo, consumo_estimado),
        },
        LinhaTributo {
            tributo: "INSS da empresa".into(),
            simples_centavos: (tem && !(anexo_iv && (falta("folha") || falta("rat")))).then(|| s(CPP) + cpp_fora),
            presumido_centavos: (!falta_cpp).then_some(cpp_presumido),
        },
    ];
    for (nome, k, l, existe) in [("ISS", ISS, &iss, tem_servico), ("ICMS", ICMS, &icms, tem_mercadoria), ("IPI", IPI, &ipi, paga_ipi)] {
        if existe || s(k) > 0 {
            let fora = if k == IPI { 0 } else { no_sublimite(l) };
            let completo = d.acima_do_sublimite.is_empty() || !existe || l.is_some();
            linhas.push(LinhaTributo { tributo: nome.into(), simples_centavos: (tem && completo).then(|| s(k) + fora), presumido_centavos: if existe { l.as_ref().map(|_| total_de(l)) } else { do_presumido(0, true) } });
        }
    }
    let simples_total = (!simples_incompleto).then_some(simples_parcial);
    let presumido_total = (!presumido_incompleto && consumo_estimado).then_some(presumido_parcial);
    let diferenca = simples_total.zip(presumido_total).map(|(s, p)| p - s);

    // ── os mesmos meses com a CBS ──
    let lado = |dif: i64| if dif >= 0 { "Simples" } else { "Lucro Presumido" };
    let outro = |dif: i64| if dif >= 0 { "Lucro Presumido" } else { "Simples" };
    let pequena = |dif: i64, a: i64, b: i64| dif.abs() < vezes(a.min(b), MARGEM);
    let cbs = presumido::pontos(i.parametros.cbs);
    let mut com_cbs = None;
    if let (Some(_), Some(_), Some(outro_das)) = (simples_total, presumido_total, &das_cbs)
        && ini.as_str() <= ULTIMA_COMPETENCIA
        && !combustiveis
    {
        let (mut devido, mut sobra) = (0, 0);
        for m in &meses {
            let (debito, credito) = dados.get(m.as_str()).map_or((0, 0), |v| v.cbs(cbs));
            devido += (debito - credito).max(0);
            sobra += (credito - debito).max(0);
        }
        let (a, b) = (outro_das.total() + fora_do_das, presumido_parcial - consumo + devido);
        let dif = b - a;
        blocos.push(Bloco {
            titulo: "Os mesmos meses com a CBS".into(),
            passos: vec![
                format!("Presumido: sai o PIS/Cofins de {} e entra a CBS de {}: receita × {} menos as compras com crédito × {}, mês a mês. Total: {}.", r(consumo), r(devido), p(cbs), p(cbs), r(b)),
                format!("Simples: a CBS fica dentro do DAS, no lugar do PIS e da Cofins. Total: {}.", r(a)),
            ],
        });
        if sobra > 0 {
            avisos.push(format!("Com a CBS, {} de crédito sobraram em alguns meses e não abateram os outros: o Presumido pode custar até isso a menos.", r(sobra)));
        }
        let frase = format!("Com a CBS de {} no lugar do PIS e da Cofins, {} custaria {} a menos {nos_meses}.", p(cbs), if dif >= 0 { "o Simples" } else { "o Lucro Presumido" }, r(dif.abs()));
        com_cbs = Some((ComCbs { simples_centavos: a, presumido_centavos: b, diferenca_centavos: dif, frase }, sobra));
    } else if combustiveis && diferenca.is_some() {
        motivos.push(format!("A CBS dos combustíveis tem regra própria e não está na conta: de {} em diante o resultado pode mudar.", mes_extenso(&primeira_cbs())));
    }

    // ── o que tira a certeza ──
    if let (Some(dif), Some(a), Some(b)) = (diferenca, simples_total, presumido_total) {
        if pequena(dif, a, b) {
            motivos.push(format!("A diferença é menor que {} do regime mais barato, o tamanho do erro que uma estimativa pode ter.", p(MARGEM)));
        }
        if let Some((c, sobra)) = &com_cbs {
            if lado(c.diferenca_centavos) != lado(dif) {
                motivos.push(format!("Com a CBS o resultado se inverte: passa a ser melhor o {}.", lado(c.diferenca_centavos)));
            } else if pequena(c.diferenca_centavos, c.simples_centavos, c.presumido_centavos) || (dif >= 0 && *sobra >= c.diferenca_centavos) {
                motivos.push("Com a CBS a diferença fica pequena demais para decidir.".into());
            }
        }
        let falta_adicional = f.as_ref().map_or(0, |f| f.adicional_a_menos);
        if falta_adicional > 0 {
            avisos.push(format!("A janela não fecha os trimestres: o adicional do IRPJ no Presumido pode ser até {} maior.", r(falta_adicional)));
            if dif < 0 && falta_adicional >= -dif {
                motivos.push("O trimestre incompleto pode mudar o resultado.".into());
            }
        }
    }
    if inf.suposicao {
        motivos.push("O escritório marcou que há suposição entre os valores informados.".into());
    }
    if n < MINIMO_DE_MESES {
        motivos.push(format!("São só {n} meses de dados: pouco para representar o ano."));
    }
    if i.atividades.len() > 1 {
        motivos.push("A empresa tem mais de uma atividade, e o DAS da receita sem nota usa um anexo só.".into());
    }
    if tem && f.is_some() && ((s(ISS) > 0 && !tem_servico) || (s(ICMS) > 0 && !tem_mercadoria)) {
        motivos.push("O anexo do Simples e a atividade do Presumido não combinam: um lado tem ISS e o outro, ICMS.".into());
    }

    // ── avisos ──
    if n < 12 {
        avisos.insert(0, format!("A base tem {n} meses terminados, não 12. Os valores são só desses meses, sem projetar o ano."));
    }
    if d.rbt12_proporcional > 0 {
        avisos.push(format!("Em {} dos {n} meses faltam os 12 meses anteriores: a alíquota do DAS usa a média, como no início de atividade. Em empresa antiga, pode ser outra.", d.rbt12_proporcional));
    }
    if d.com_fator_r > 0 {
        avisos.push(format!("Fator R: Anexo III em {} e Anexo V em {} dos {n} meses.", d.com_fator_r - d.fora_do_fator_r, d.fora_do_fator_r));
    }
    if !d.nao_separados.is_empty() {
        avisos.push(format!("Em {} meses as notas somam mais que a receita lançada: o DAS deles ficou sem separar o que já foi recolhido antes.", d.nao_separados.len()));
    }
    let vazios = n - com_receita.len();
    if vazios > 0 {
        avisos.push(format!("Sem receita em {vazios} dos {n} meses."));
    }
    let sem_grupo: i64 = meses.iter().filter_map(|m| dados.get(m.as_str())).map(Mes::sem_grupo).sum();
    if sem_grupo > 0 {
        let igual = "de receita sem grupo da DRE";
        avisos.retain(|a| !a.contains(igual));
        avisos.push(format!("{} {igual} ficaram fora dos dois lados: classifique no plano de contas.", r(sem_grupo)));
    }

    // ── conclusão ──
    let da_receita = |v: i64| if receita > 0 { format!(" ({} da receita)", p(((v.abs() as i128 * 10_000 + receita as i128 / 2) / receita as i128) as i64)) } else { String::new() };
    let mut virada = Vec::new();
    let (situacao, conclusao) = if let Some(e) = &sem_simples {
        ("sem_simples", format!("Não dá para comparar: a conta do Simples parou em {e}"))
    } else if let (Some(dif), true) = (diferenca, faltam.is_empty()) {
        let quanto = r(dif.abs());
        virada.push(format!("Vira se o {} ficar mais de {quanto} mais caro, ou o {} mais barato nesse valor{}.", lado(dif), outro(dif), da_receita(dif)));
        for (nome, l) in [("ISS", &iss), ("ICMS", &icms)] {
            if let Some(Local { base, pontos: Some(pt), .. }) = l
                && *base > 0
                && d.acima_do_sublimite.is_empty()
            {
                let empate = pt - ((dif as i128 * 10_000) / *base as i128) as i64;
                if (0..=10_000).contains(&empate) && empate != *pt {
                    virada.push(format!("Com {nome} de {} em vez de {}, os dois empatam.", p(empate), p(*pt)));
                }
            }
        }
        if motivos.is_empty() {
            (if dif >= 0 { "simples" } else { "presumido" }, format!("O {} teria custado {quanto} a menos que o {} {nos_meses}.", lado(dif), outro(dif)))
        } else {
            ("a_confirmar", format!("A confirmar. Pela conta de hoje, o {} custaria {quanto} a menos que o {} {nos_meses}, mas isso ainda não decide.", lado(dif), outro(dif)))
        }
    } else {
        if tem && f.is_some() && !simples_incompleto && consumo_estimado {
            let resta = simples_parcial - presumido_parcial;
            virada.push(if resta > 0 {
                format!("Sem o que falta, o Presumido soma {} e o Simples, {}. Os dois empatam se o que falta somar {}{}.", r(presumido_parcial), r(simples_parcial), r(resta), da_receita(resta))
            } else {
                format!("Mesmo sem o que falta, o Presumido já soma {}, {} acima do Simples ({}).", r(presumido_parcial), r(-resta), r(simples_parcial))
            });
        }
        if faltam.is_empty() {
            ("a_confirmar", "A confirmar: a CBS dos combustíveis não é estimada, e sem ela não dá para dizer qual regime custa menos.".to_string())
        } else {
            ("falta_informar", format!("Ainda não dá para dizer qual regime custa menos. {} informar: {}.", if faltam.len() == 1 { "Falta" } else { "Faltam" }, faltam.iter().map(|x| x.texto.as_str()).collect::<Vec<_>>().join("; ")))
        }
    };
    if situacao == "falta_informar" || situacao == "sem_simples" {
        motivos.clear();
    }

    let mut premissas = vec![
        "Estimativa para planejar, a confirmar pelo contador. Compara o que cada regime teria custado nesses meses, pelas regras de cada mês; não é previsão.".to_string(),
        "Os dois lados cobrem os mesmos tributos: IRPJ, CSLL, PIS, Cofins ou CBS, INSS da empresa, ISS, ICMS e IPI, conforme a atividade.".into(),
        "INSS da empresa: 20% sobre salários e pró-labore; RAT e terceiros só sobre salários. Usa o valor lançado: se a folha foi lançada líquida, informe o valor bruto. No Anexo IV, os 20% e o RAT são pagos fora do DAS, sem terceiros.".into(),
    ];
    if folha_informada && fator_r {
        premissas.push("No fator R, o valor informado entra no lugar do lançado, igual em todos os meses, e o resto da folha lançada continua na conta. Se FGTS e INSS da empresa não estão nos lançamentos, o fator real pode ser um pouco maior.".into());
    }
    if com_cbs.is_some() {
        premissas.push("A CBS é cobrada por fora do preço. A conta trata como custo da empresa, mas o cliente que toma crédito a recupera: o efeito real depende de para quem a empresa vende. A alíquota é a cheia, sem reduções por setor.".into());
    }
    let ausentes = [
        "FGTS e o INSS descontado do empregado e do sócio: são iguais nos dois regimes.",
        "ICMS-ST, diferencial de alíquota e o ICMS embutido nas compras.",
        "Imposto de renda do sócio e a tributação dos lucros distribuídos.",
        "Desoneração da folha, incentivos e benefícios fiscais, retenções na fonte e IBS.",
        "Honorários e obrigações acessórias, que costumam custar mais no Presumido.",
        "Opção do Simples por recolher a CBS por fora do DAS.",
        "Se a empresa pode estar no Simples: atividade, sócios e débitos.",
    ];
    if d.separado {
        premissas.push("Receita com ICMS-ST ou PIS e Cofins já recolhidos antes, provada pela nota, sai do DAS e do PIS/Cofins do Presumido. No ICMS informado, conte só o que a empresa ainda pagaria.".into());
    }

    let achados = Achados {
        salarios_mes_centavos: achado(folha.salarios).map(media),
        pro_labore_mes_centavos: achado(folha.pro_labore).map(media),
        contas_da_folha: folha.contas.into_iter().map(|(_, c)| c).collect::<BTreeSet<_>>().into_iter().collect(),
        iss_centavos: (!iss_lancado.is_empty()).then(|| iss_lancado.values().sum()),
        icms_centavos: (!icms_lancado.is_empty()).then(|| icms_lancado.values().sum()),
    };
    Ok(Painel {
        no_simples: esta_no_simples,
        opcoes: &presumido::ATIVIDADES,
        atividades: i.atividades.to_vec(),
        informado: inf.clone(),
        achados,
        campos,
        comparacao: Comparacao {
            de: ini.clone(),
            ate: fim.into(),
            meses: meses.clone(),
            janela,
            receita_centavos: receita,
            situacao,
            conclusao,
            motivos,
            faltam,
            virada,
            linhas,
            simples_centavos: simples_total,
            presumido_centavos: presumido_total,
            diferenca_centavos: diferenca,
            com_cbs: com_cbs.map(|c| c.0),
            blocos,
            premissas,
            nao_entra: ausentes.map(String::from).to_vec(),
            avisos,
        },
        opcao: proxima_opcao(hoje, esta_no_simples),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    const HOJE: &str = "2026-12-27";

    fn so(a: &str) -> Vec<Parte> {
        vec![Parte { atividade: a.into(), parte_pontos: 10_000 }]
    }
    fn l(mes: &str, tipo: &str, grupo: &str, categoria: &str, centavos: i64) -> Linha {
        Linha { mes: mes.into(), tipo: tipo.into(), grupo: grupo.into(), categoria: categoria.into(), centavos }
    }
    /// Um mês de dezembro de 2024 em diante, por índice.
    fn base(meses: i32, f: impl Fn(i64) -> (i64, i64, i64, i64)) -> Vec<Linha> {
        (0..meses)
            .flat_map(|k| {
                let m = somar_meses("2024-12", k).unwrap();
                let (rec, compras, sal, pro) = f(k as i64);
                [
                    l(&m, "receita", "receita_bruta", "Vendas", rec),
                    l(&m, "despesa", "custos", "Compras", compras),
                    l(&m, "despesa", "despesas_operacionais", "Salários", sal),
                    l(&m, "despesa", "despesas_operacionais", "Pró-labore", pro),
                ]
                .into_iter()
                .filter(|l| l.centavos != 0)
            })
            .collect()
    }
    struct Caso<'a> {
        regime: &'a str,
        anexo: &'a str,
        fator_r: bool,
        atividades: Vec<Parte>,
        informado: Informado,
        linhas: Vec<Linha>,
        itens: BTreeMap<String, Vec<VendaItem>>,
    }
    impl Caso<'_> {
        fn em(&self, comp: &str) -> Result<Painel, String> {
            painel(&Insumos {
                competencia: comp,
                hoje: HOJE,
                regime: Some(self.regime),
                anexo: Some(self.anexo),
                fator_r: self.fator_r,
                cnae: None,
                atividades: &self.atividades,
                informado: &self.informado,
                linhas: &self.linhas,
                itens: &self.itens,
                primeiro_mes: self.linhas.iter().map(|l| l.mes.as_str()).min(),
                parametros: Parametros::default(),
            })
        }
        fn conta(&self) -> Comparacao {
            self.em("2026-11").unwrap().comparacao
        }
    }
    fn comercio() -> Caso<'static> {
        Caso {
            regime: "simples_nacional",
            anexo: "I",
            fator_r: false,
            atividades: so("comercio_industria"),
            informado: Informado { icms_pontos: Some(400), rat_pontos: Some(200), terceiros_pontos: Some(580), ..Default::default() },
            linhas: base(24, |k| (9_000_037 + 150_000 * k, 5_000_000 + 70_000 * k, 1_200_000, 500_000)),
            itens: BTreeMap::new(),
        }
    }
    fn servico() -> Caso<'static> {
        Caso {
            regime: "simples_nacional",
            anexo: "V",
            fator_r: true,
            atividades: so("servicos"),
            informado: Informado { iss_pontos: Some(300), rat_pontos: Some(100), terceiros_pontos: Some(580), ..Default::default() },
            linhas: base(24, |k| (13_000_019 + k % 5 * 700_000, 900_000 + 10_000 * k, 1_400_000, 800_000)),
            itens: BTreeMap::new(),
        }
    }
    fn linha(c: &Comparacao, t: &str) -> (Option<i64>, Option<i64>) {
        c.linhas.iter().find(|l| l.tributo == t).map(|l| (l.simples_centavos, l.presumido_centavos)).unwrap()
    }

    // os dois casos completos foram refeitos em Python, sem o motor (o DAS, com scripts/revisao/das.py)
    #[test]
    fn comercio_de_doze_meses() {
        let c = comercio().conta();
        assert_eq!((c.de.as_str(), c.ate.as_str(), c.meses.len(), c.receita_centavos), ("2025-12", "2026-11", 12, 139_500_444));
        let presumido: Vec<_> = ["IRPJ", "CSLL", "PIS e Cofins", "INSS da empresa", "ICMS"].iter().map(|t| linha(&c, t).1.unwrap()).collect();
        assert_eq!(presumido, [1_674_004, 1_506_604, 5_091_762, 5_203_200, 5_580_012]);
        assert_eq!((c.simples_centavos, c.presumido_centavos, c.diferenca_centavos), (Some(12_470_074), Some(19_055_582), Some(6_585_508)));
        assert_eq!(c.linhas.iter().map(|l| l.simples_centavos.unwrap()).sum::<i64>(), 12_470_074);
        assert_eq!(c.com_cbs.as_ref().map(|x| (x.simples_centavos, x.presumido_centavos)), Some((12_470_074, 20_703_068)));
        assert_eq!(c.situacao, "simples", "{:?}", c.motivos);
        assert_eq!(c.conclusao, "O Simples teria custado R$ 65.855,08 a menos que o Lucro Presumido nos 12 meses.");
        assert!(c.motivos.is_empty() && c.faltam.is_empty());
    }

    #[test]
    fn servico_com_diferenca_pequena_fica_a_confirmar() {
        let c = servico().conta();
        let presumido: Vec<_> = ["IRPJ", "CSLL", "PIS e Cofins", "INSS da empresa", "ISS"].iter().map(|t| linha(&c, t).1.unwrap()).collect();
        assert_eq!(presumido, [11_480_020, 4_996_808, 6_332_762, 6_422_400, 5_205_012]);
        assert_eq!((c.simples_centavos, c.presumido_centavos, c.diferenca_centavos), (Some(33_847_890), Some(34_437_002), Some(589_112)));
        assert_eq!(c.com_cbs.as_ref().unwrap().diferenca_centavos, 10_958_774);
        assert_eq!(c.situacao, "a_confirmar");
        assert!(c.motivos[0].contains("menor que 10%") && c.conclusao.starts_with("A confirmar."));
        // com o ISS da virada, os dois lados quase empatam
        assert!(c.virada.iter().any(|v| v == "Com ISS de 2,67% em vez de 3%, os dois empatam."), "{:?}", c.virada);
        let mut x = servico();
        x.informado.iss_pontos = Some(267);
        assert!(x.conta().diferenca_centavos.unwrap().abs() < c.receita_centavos / 10_000);
    }

    #[test]
    fn sem_dado_obrigatorio_nao_ha_vencedor() {
        for (campo, tirar) in [
            ("icms", (|i| i.icms_pontos = None) as fn(&mut Informado)),
            ("rat", |i| i.rat_pontos = None),
            ("terceiros", |i| i.terceiros_pontos = None),
        ] {
            let mut x = comercio();
            tirar(&mut x.informado);
            let c = x.conta();
            assert_eq!((c.situacao, c.diferenca_centavos, c.presumido_centavos), ("falta_informar", None, None), "{campo}");
            assert_eq!(c.faltam.iter().map(|f| f.campo).collect::<Vec<_>>(), [campo]);
            assert!(c.com_cbs.is_none() && c.motivos.is_empty() && c.virada.len() == 1);
        }
        // o que falta para empatar: 12.470.074 − (19.055.582 − 5.580.012) já passou do Simples
        let mut x = comercio();
        x.informado.icms_pontos = None;
        assert_eq!(x.conta().virada, ["Mesmo sem o que falta, o Presumido já soma R$ 134.755,70, R$ 10.054,96 acima do Simples (R$ 124.700,74)."]);
        x.informado = Informado::default();
        assert!(x.conta().virada[0].contains("empatam se o que falta somar"), "{:?}", x.conta().virada);
        // folha que não está nos lançamentos: não vira zero
        x = comercio();
        x.linhas.retain(|l| l.grupo != "despesas_operacionais");
        assert_eq!(x.conta().faltam[0].campo, "folha");
        x.informado.salarios_mes_centavos = Some(1_200_000);
        x.informado.pro_labore_mes_centavos = Some(500_000);
        assert_eq!(x.conta().diferenca_centavos, comercio().conta().diferenca_centavos);
        // atividade ou anexo por informar
        x = comercio();
        x.atividades.clear();
        assert_eq!(x.conta().faltam[0].campo, "atividade");
        x = comercio();
        x.regime = "lucro_presumido";
        assert_eq!((x.conta().faltam[0].campo, x.conta().presumido_centavos), ("anexo", Some(19_055_582)));
        x.informado.anexo = Some("I".into());
        assert_eq!(x.conta().diferenca_centavos, comercio().conta().diferenca_centavos);
    }

    /// Caso 439 da revisão do Presumido: receita de R$ 60.000 e folha lançada de R$ 17.200 por mês.
    #[test]
    fn o_informado_completa_a_folha_lancada() {
        let mut x = servico();
        x.linhas = base(24, |_| (6_000_000, 0, 1_200_000, 200_000));
        for k in 0..24 {
            x.linhas.push(l(&somar_meses("2024-12", k).unwrap(), "despesa", "despesas_operacionais", "FGTS", 320_000));
        }
        // 17.200 ÷ 60.000 = 28,66% → III. (720.000 × 13,5% − 17.640) ÷ 720.000 = 11,05% → 6.630,00 por mês
        let so_lancada = x.conta();
        assert_eq!(so_lancada.simples_centavos, Some(12 * 663_000));
        // informar o mesmo pró-labore não muda nada
        x.informado.pro_labore_mes_centavos = Some(200_000);
        let c = x.conta();
        assert_eq!((c.simples_centavos, c.presumido_centavos), (so_lancada.simples_centavos, so_lancada.presumido_centavos));
        assert!(c.blocos.iter().flat_map(|b| &b.passos).any(|p| p.contains("pró-labore pelo valor informado; o resto, das contas Salários")));
        // o valor diferente troca só o pró-labore: 12.000 + 1.500 + 3.200 = 16.700 → 27,83% → V.
        // (720.000 × 19,5% − 9.900) ÷ 720.000 = 18,125% → 10.875,00 por mês
        x.informado.pro_labore_mes_centavos = Some(150_000);
        assert_eq!(x.conta().simples_centavos, Some(12 * 1_087_500));
        // INSS do Presumido: (12.000 + 1.500) × 20% + 12.000 × 6,8% = 3.516,00
        assert_eq!(linha(&x.conta(), "INSS da empresa").1, Some(12 * 351_600));
        // salário informado: 11.600 + 2.000 + 3.200 = 16.800 → 28% → III
        x.informado = Informado { salarios_mes_centavos: Some(1_160_000), pro_labore_mes_centavos: None, ..x.informado };
        assert_eq!(x.conta().simples_centavos, Some(12 * 663_000));
        // empresa nova: a folha informada não é multiplicada além dos meses da média
        x.linhas.retain(|l| l.mes.as_str() >= "2026-01");
        assert_eq!(x.conta().simples_centavos, Some(11 * 663_000));
    }

    /// Caso 332: só salários lançados. O pró-labore falta; não é zero.
    #[test]
    fn folha_lancada_pela_metade_nao_aponta_vencedor() {
        for (some, falta) in [("Pró-labore", "pró-labore por mês"), ("Salários", "salários por mês")] {
            let mut x = servico();
            x.linhas.retain(|l| l.categoria != some);
            let c = x.conta();
            assert_eq!((c.situacao, c.diferenca_centavos, c.presumido_centavos), ("falta_informar", None, None), "{some}");
            assert!(c.com_cbs.is_none() && c.faltam.len() == 1 && c.faltam[0].texto.starts_with(falta), "{:?}", c.faltam);
            // zero informado é resposta
            let zero = Some(0);
            if some == "Salários" { x.informado.salarios_mes_centavos = zero } else { x.informado.pro_labore_mes_centavos = zero }
            assert!(x.conta().faltam.is_empty() && x.conta().diferenca_centavos.is_some());
        }
    }

    #[test]
    fn suposicao_e_cbs_que_inverte_ficam_a_confirmar() {
        let mut x = comercio();
        x.informado.suposicao = true;
        assert_eq!(x.conta().situacao, "a_confirmar");
        // sem folha e com ICMS baixo o Presumido ganha hoje; com a CBS e poucas compras, perde
        let mut x = comercio();
        x.informado = Informado { icms_pontos: Some(50), salarios_mes_centavos: Some(0), pro_labore_mes_centavos: Some(0), ..Default::default() };
        let c = x.conta();
        assert!(c.diferenca_centavos.unwrap() < 0);
        assert_eq!(c.situacao, "presumido", "{:?}", c.motivos);
        x.linhas.retain(|l| l.grupo != "custos");
        let c = x.conta();
        assert_eq!(c.situacao, "a_confirmar");
        assert!(c.motivos.iter().any(|m| m.contains("se inverte")));
    }

    #[test]
    fn a_janela_e_a_que_existe_e_so_com_mes_terminado() {
        // dezembro de 2026 ainda não terminou
        let mut x = comercio();
        x.linhas = base(25, |k| (9_000_037 + 150_000 * k, 5_000_000 + 70_000 * k, 1_200_000, 500_000));
        let c = x.em("2026-12").unwrap().comparacao;
        assert_eq!((c.ate.as_str(), c.diferenca_centavos), ("2026-11", Some(6_585_508)));
        // 11 meses: soma só os 11, e o trimestre incompleto aparece
        x.linhas.retain(|l| l.mes.as_str() >= "2026-01" && l.mes.as_str() <= "2026-11");
        let c = x.conta();
        assert_eq!((c.meses.len(), c.janela.as_str()), (11, "janeiro de 2026 a novembro de 2026 (11 meses)"));
        assert!(c.avisos[0].contains("11 meses terminados, não 12") && c.conclusao.contains("nos 11 meses"));
        assert_eq!(c.receita_centavos, x.linhas.iter().filter(|l| l.tipo == "receita").map(|l| l.centavos).sum::<i64>());
        // poucos meses não decidem
        x.linhas.retain(|l| l.mes.as_str() >= "2026-09");
        assert!(x.conta().motivos.iter().any(|m| m.contains("só 3 meses")));
        x.linhas.clear();
        assert!(x.em("2026-11").is_err());
        assert!(comercio().em("2026-13").is_err());
    }

    /// Receita igual todo mês: 12 meses que cortam o trimestre dão o mesmo que quatro trimestres inteiros.
    #[test]
    fn trimestre_cortado_nao_muda_o_total() {
        let mut x = servico();
        x.linhas = base(24, |_| (15_000_000, 0, 1_000_000, 0));
        x.informado.pro_labore_mes_centavos = Some(0);
        let cortado = x.conta();
        let inteiro = x.em("2026-09").unwrap().comparacao;
        assert_eq!(linha(&cortado, "IRPJ").1, linha(&inteiro, "IRPJ").1);
        assert_eq!(linha(&cortado, "CSLL").1, linha(&inteiro, "CSLL").1);
        assert!(!cortado.avisos.iter().any(|a| a.contains("adicional do IRPJ no Presumido")));
        // sem os meses de antes, o adicional fica a menos, e a tela diz quanto
        x.linhas.retain(|l| l.mes.as_str() >= "2026-01");
        let c = x.conta();
        // out e nov: 96.000 de base; adicional certo (96.000 − 40.000) × 10%, usado (96.000 − 60.000) × 10%
        assert!(c.avisos.iter().any(|a| a.contains("até R$ 2.000,00 maior")), "{:?}", c.avisos);
    }

    #[test]
    fn anexo_iv_paga_o_inss_fora_do_das() {
        let mut x = servico();
        (x.anexo, x.fator_r) = ("IV", false);
        let c = x.conta();
        // 20% de 22.000 + 1% de 14.000, por 12 meses
        assert_eq!(linha(&c, "INSS da empresa").0, Some((440_000 + 14_000) * 12));
        x.informado.rat_pontos = None;
        let c = x.conta();
        assert_eq!((c.simples_centavos, c.situacao), (None, "falta_informar"));
        assert!(c.virada.is_empty());
    }

    #[test]
    fn acima_do_limite_e_do_sublimite() {
        let mut x = comercio();
        x.linhas = base(24, |_| (35_000_000, 20_000_000, 1_200_000, 500_000));
        let c = x.conta();
        // ICMS fora do DAS: o mesmo valor dos dois lados
        assert_eq!(linha(&c, "ICMS"), (Some(35_000_000 * 12 / 25), Some(35_000_000 * 12 / 25)));
        x.linhas = base(24, |_| (45_000_000, 20_000_000, 1_200_000, 500_000));
        let c = x.conta();
        assert_eq!((c.situacao, c.simples_centavos), ("sem_simples", None));
        assert!(c.conclusao.contains("passa do limite"));
    }

    #[test]
    fn nota_com_imposto_ja_recolhido_sai_dos_dois_lados() {
        let mut x = comercio();
        let inteiro = x.conta();
        // novembro inteiro de revenda com ICMS-ST e monofásica
        let receita = 9_000_037 + 150_000 * 23;
        x.itens.insert("2026-11".into(), vec![VendaItem { cfop: "5405".into(), ncm: "22021000".into(), icms: "500".into(), pis: "04".into(), centavos: receita, ..Default::default() }]);
        let c = x.conta();
        assert!(c.simples_centavos < inteiro.simples_centavos);
        assert_eq!(linha(&inteiro, "PIS e Cofins").1.unwrap() - linha(&c, "PIS e Cofins").1.unwrap(), presumido::pis_cofins(receita));
        assert_eq!(c.linhas.iter().map(|l| l.simples_centavos.unwrap()).sum::<i64>(), c.simples_centavos.unwrap());
        // com a CBS, só o ICMS continua fora do DAS
        assert!(c.com_cbs.as_ref().unwrap().simples_centavos > c.simples_centavos.unwrap());
        assert!(c.com_cbs.unwrap().simples_centavos < inteiro.simples_centavos.unwrap());
        // notas acima da receita lançada: o mês fica sem separar, com aviso
        x.itens.get_mut("2026-11").unwrap()[0].centavos += 100;
        let c = x.conta();
        assert_eq!(c.simples_centavos, inteiro.simples_centavos);
        assert!(c.avisos.iter().any(|a| a.contains("as notas somam mais")));
    }

    #[test]
    fn iss_lancado_por_quem_ja_esta_no_presumido() {
        let mut x = servico();
        x.regime = "lucro_presumido";
        x.informado.anexo = Some("III".into());
        x.informado.iss_pontos = None;
        for k in 12..24 {
            x.linhas.push(l(&somar_meses("2024-12", k).unwrap(), "despesa", "deducoes", "ISS sobre serviços", 300_000));
        }
        assert_eq!(linha(&x.conta(), "ISS").1, Some(3_600_000));
        x.linhas.pop();
        assert!(x.conta().faltam[0].texto.contains("lançado em só 11 dos 12 meses"));
    }

    #[test]
    fn combustiveis_so_decidem_antes_da_cbs() {
        let mut x = comercio();
        x.atividades = so("combustiveis");
        let c = x.conta();
        assert_eq!((c.situacao, c.com_cbs), ("a_confirmar", None));
        assert!(c.motivos.iter().any(|m| m.contains("CBS dos combustíveis")));
    }

    #[test]
    fn datas_da_opcao() {
        let d = |s: &str| parse_data(s).unwrap();
        let sai = proxima_opcao(d(HOJE), true);
        assert_eq!((sai.ate.as_str(), sai.vale_em), ("2026-12-31", 2027));
        assert_eq!(proxima_opcao(d("2027-01-02"), true).vale_em, 2028);
        let entra = proxima_opcao(d(HOJE), false);
        assert_eq!((entra.ate.as_str(), entra.vale_em), ("2027-09-30", 2028));
        assert!(entra.texto.contains("acabou em 15/10/2026"));
        assert_eq!(proxima_opcao(d("2026-10-15"), false).vale_em, 2027);
    }

    #[test]
    fn limites_do_que_se_informa() {
        assert!(Informado::default().validar().is_ok());
        for ruim in [
            Informado { iss_pontos: Some(501), ..Default::default() },
            Informado { icms_pontos: Some(-1), ..Default::default() },
            Informado { anexo: Some("VI".into()), ..Default::default() },
            Informado { salarios_mes_centavos: Some(-1), ..Default::default() },
        ] {
            assert!(ruim.validar().is_err());
        }
        assert!(serde_json::from_str::<Informado>(r#"{"iss": 5}"#).is_err());
    }
}
