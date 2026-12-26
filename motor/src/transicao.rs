//! Transição da reforma no fechamento do último mês de PIS e Cofins
//! ([`ULTIMA_COMPETENCIA`], hoje fevereiro de 2027). Para clientes do Lucro
//! Presumido e do Lucro Real, o checklist ganha itens com o valor em jogo
//! calculado aqui (sem I/O): o último PIS/Cofins, o saldo credor que sobra, a
//! retenção nas notas de serviço que cai depois dele e a primeira CBS contra o
//! PIS/Cofins de hoje.
//!
//! São estimativas para o escritório planejar o fechamento; a apuração oficial é
//! a da EFD-Contribuições e, depois, a da CBS. Regras a conferir com um
//! especialista tributário (docs/piloto/regras-para-validar.md, item 27).

use serde::Serialize;

use crate::reforma::Parametros;
use crate::simples::{arred, brl, pct};

/// O último mês de apuração de PIS e Cofins; a CBS começa no mês seguinte. **A data mora só aqui**:
/// meses, prazos e textos dos itens saem dela. Era 2026-12; o acordo homologado no STF em
/// 21/12/2026 levou o início da CBS para 1º/03/2027, e o Plenário ainda vai julgar. Se a data mudar
/// de novo, ajuste também [`ORIGEM_DA_DATA`]. Os itens intocados do mês antigo saem sozinhos na
/// próxima leitura; os que alguém marcou ou anotou pedem uma migração como a 0056.
pub const ULTIMA_COMPETENCIA: &str = "2027-02";
/// Quando a CBS começaria pela LC 214/2025, sem o adiamento: daqui até [`ULTIMA_COMPETENCIA`] a tela avisa.
pub const INICIO_ORIGINAL_DA_CBS: &str = "2027-01";
/// De onde vem a data e o que falta para ela ser definitiva: aparece na tela.
pub const ORIGEM_DA_DATA: &str = "A data vem do acordo homologado no STF em 21/12/2026 (ministro Dias Toffoli) e do comunicado conjunto da Receita Federal e do Comitê Gestor do IBS de 23/12/2026. Falta o Plenário do STF confirmar: ainda pode mudar.";
/// PIS (0,65%) + Cofins (3%) no regime cumulativo (Lucro Presumido).
pub const CUMULATIVO: f64 = 0.0365;
/// PIS (1,65%) + Cofins (7,6%) no regime não cumulativo (Lucro Real).
pub const NAO_CUMULATIVO: f64 = 0.0925;
/// Das 4,65% retidas nos serviços a empresas (PIS 0,65%, Cofins 3%, CSLL 1%), a parte que acaba.
pub const RETENCAO_QUE_ACABA: f64 = 0.0365;

/// Os itens da transição valem só no fechamento de [`ULTIMA_COMPETENCIA`], para quem paga PIS/Cofins fora do Simples.
pub fn aplica(competencia: &str, regime: Option<&str>) -> bool {
    competencia == ULTIMA_COMPETENCIA && matches!(regime, Some("lucro_presumido" | "lucro_real"))
}

/// O que a conta precisa do mês, já lido da base.
#[derive(Debug, Clone)]
pub struct Base {
    /// lucro_presumido | lucro_real
    pub regime: String,
    /// Receita bruta do mês, em reais.
    pub receita: f64,
    /// A parte da receita que é de serviços.
    pub servicos: f64,
    /// Compras que dão crédito (custos e despesas sem folha, impostos e financeiras).
    pub compras_credito: f64,
    /// De onde vêm os números: "fevereiro de 2027" ou a média dos meses anteriores.
    pub origem: String,
    pub parametros: Parametros,
}

/// O valor em jogo num item do checklist, com a conta.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Estimativa {
    pub centavos: i64,
    pub legenda: String,
    pub passos: Vec<String>,
    pub premissas: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ItemTransicao {
    pub chave: &'static str,
    pub titulo: String,
    pub descricao: String,
    /// Prazo em dia útil do mês seguinte à competência.
    pub dia_util: u32,
    pub estimativa: Option<Estimativa>,
}

const MESES: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

/// "2026-12" → "dezembro de 2026".
pub fn mes_extenso(c: &str) -> String {
    crate::util::parse_competencia(c).map(|(a, m)| format!("{} de {a}", MESES[m as usize - 1])).unwrap_or_else(|| c.to_string())
}

/// O primeiro mês da CBS (AAAA-MM): o seguinte ao último de PIS e Cofins.
pub fn primeira_cbs() -> String {
    crate::util::somar_meses(ULTIMA_COMPETENCIA, 1).unwrap_or_default()
}

fn centavos(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

/// O PIS/Cofins do mês pelo regime: (a recolher, débito, crédito, passos).
fn pis_cofins(b: &Base) -> (f64, f64, f64, Vec<String>) {
    let receita = format!("Receita bruta do mês: {}.", brl(b.receita));
    if b.regime == "lucro_real" {
        let debito = arred(b.receita * NAO_CUMULATIVO, 2);
        let credito = arred(b.compras_credito * NAO_CUMULATIVO, 2);
        let liquido = arred(debito - credito, 2);
        let passos = vec![
            receita,
            format!("Débito: {} × 9,25% (PIS 1,65% + Cofins 7,6%) = {}.", brl(b.receita), brl(debito)),
            format!("Crédito: compras com crédito de {} × 9,25% = {}.", brl(b.compras_credito), brl(credito)),
            if liquido >= 0.0 {
                format!("A recolher: {} − {} = {}.", brl(debito), brl(credito), brl(liquido))
            } else {
                format!("Crédito maior que o débito: sobram {} de saldo credor no mês.", brl(-liquido))
            },
        ];
        (liquido, debito, credito, passos)
    } else {
        let valor = arred(b.receita * CUMULATIVO, 2);
        let passos = vec![receita, format!("PIS 0,65% + Cofins 3% (cumulativos) = {} × 3,65% = {}.", brl(b.receita), brl(valor))];
        (valor, valor, 0.0, passos)
    }
}

fn premissa_compras() -> String {
    "Compras com crédito = custos e despesas sem folha, impostos e financeiras (a mesma regra do simulador da reforma); a lista exata de créditos é do especialista.".into()
}

/// Os itens da transição do cliente, com o valor de cada um.
pub fn itens(b: &Base) -> Vec<ItemTransicao> {
    let real = b.regime == "lucro_real";
    let base_origem = format!("Base: {}.", b.origem);
    let (ultimo, primeira) = (mes_extenso(ULTIMA_COMPETENCIA), mes_extenso(&primeira_cbs()));
    let fim = crate::util::fim_do_mes(ULTIMA_COMPETENCIA).map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_default();
    let (pc, debito, credito, passos_pc) = pis_cofins(b);
    let mut out = Vec::new();

    // 1. o último PIS/Cofins
    let mut premissas = vec![base_origem.clone(), format!("Estimativa para planejar; o valor oficial é o da EFD-Contribuições de {ultimo}."), "A conta não tira o ICMS da base nem dos créditos: quem paga ICMS tende a ter um valor menor na EFD-Contribuições.".into(), ORIGEM_DA_DATA.into()];
    if real {
        premissas.push(premissa_compras());
    }
    out.push(ItemTransicao {
        chave: "ultimo_pis_cofins",
        titulo: format!("Apurar o último PIS/Cofins ({ultimo})"),
        descricao: format!("PIS e Cofins seguem até {fim}. Apurar {ultimo}, gerar o DARF que vence em {primeira} e conferir a EFD-Contribuições do mês. {ORIGEM_DA_DATA}"),
        dia_util: 4,
        estimativa: Some(Estimativa {
            centavos: centavos(pc.abs()),
            legenda: if pc >= 0.0 { "a recolher (estimativa)".into() } else { "de saldo credor no mês (estimativa)".into() },
            passos: passos_pc.clone(),
            premissas,
        }),
    });

    // 2. o saldo credor que sobra (Lucro Real)
    if real {
        out.push(ItemTransicao {
            chave: "saldo_credor",
            titulo: format!("Levantar o saldo credor de PIS/Cofins em {fim}"),
            descricao: format!("A partir de {primeira} não há mais PIS/Cofins para abater o saldo (data que ainda depende do Plenário do STF). Levantar o valor na EFD-Contribuições, com a origem de cada crédito, para a compensação ou o ressarcimento previstos na transição (LC 214/2025; conferir a regra com o especialista)."),
            dia_util: 4,
            // só o crédito que o débito do mês não consome soma ao saldo
            estimativa: (pc < 0.0).then(|| Estimativa {
                centavos: centavos(-pc),
                legenda: "de saldo credor gerado no mês, a somar ao acumulado".into(),
                passos: vec![
                    format!("Créditos do mês: compras com crédito de {} × 9,25% = {}.", brl(b.compras_credito), brl(credito)),
                    format!("Débito do mês: {}.", brl(debito)),
                    format!("Sobra para o saldo: {} − {} = {}.", brl(credito), brl(debito), brl(-pc)),
                    "O saldo acumulado dos meses anteriores está na EFD-Contribuições, não nos lançamentos.".into(),
                ],
                premissas: vec![base_origem.clone(), premissa_compras(), ORIGEM_DA_DATA.into()],
            }),
        });
    }

    // 3. a retenção nas notas de serviço
    if b.servicos > 0.0 {
        let menos = arred(b.servicos * RETENCAO_QUE_ACABA, 2);
        out.push(ItemTransicao {
            chave: "retencao_servicos",
            titulo: "Confirmar com o contador a retenção nas notas de serviço".into(),
            descricao: format!("PIS e Cofins seguem até {fim}, e a retenção de 4,65% (PIS, Cofins e CSLL) só deve cair para 1% (só a CSLL) depois disso. As fontes divergem sobre a retenção em janeiro e fevereiro de 2027: não reduzir por conta própria, nem nas notas emitidas nem ao pagar serviços; confirmar com o contador."),
            dia_util: 1,
            estimativa: Some(Estimativa {
                centavos: centavos(menos),
                legenda: "a menos retido por mês, se confirmado: mais caixa".into(),
                passos: vec![
                    format!("Receita de serviços do mês: {}.", brl(b.servicos)),
                    format!("Retenção que acaba: PIS 0,65% + Cofins 3% = {} × 3,65% = {} por mês.", brl(b.servicos), brl(menos)),
                    "Continuam: CSLL de 1% e IR de 1,5%, quando houver.".into(),
                ],
                premissas: vec![
                    base_origem.clone(),
                    "Considera todas as notas de serviço emitidas a empresas que retêm; serviço a pessoa física não tem retenção.".into(),
                    "Receita de serviços = categorias de receita com \"serviço\" no nome.".into(),
                    ORIGEM_DA_DATA.into(),
                ],
            }),
        });
    }

    // 4. a primeira CBS contra o PIS/Cofins de hoje
    let p = &b.parametros;
    let cbs_debito = arred(b.receita * p.cbs, 2);
    let cbs_credito = arred(b.compras_credito * p.cbs, 2);
    let cbs = arred((cbs_debito - cbs_credito).max(0.0), 2);
    let hoje = pc.max(0.0);
    let diferenca = arred(cbs - hoje, 2);
    out.push(ItemTransicao {
        chave: "primeira_cbs",
        titulo: format!("Preparar a CBS de {primeira}"),
        descricao: format!(
            "A partir de {primeira} (data que ainda depende do Plenário do STF), a CBS substitui PIS e Cofins, com crédito nas compras, e o IBS entra com {}. Atualizar o cadastro dos produtos e serviços, o emissor de notas (CBS e IBS destacados) e rever os preços com o cliente. Quem tem estoque pode ter crédito de CBS sobre o que estiver parado na virada (LC 214/2025, art. 381): guardar o inventário de 31/12/2026 e o de {fim}, porque a data que vale está em aberto, e confirmar com o contador.",
            pct(p.ibs, 1)
        ),
        dia_util: 1,
        estimativa: Some(Estimativa {
            centavos: centavos(cbs),
            legenda: format!("de CBS por mês (estimativa), contra {} de PIS/Cofins hoje", brl(hoje)),
            passos: vec![
                format!("Débito de CBS: receita de {} × {} = {}.", brl(b.receita), pct(p.cbs, 1), brl(cbs_debito)),
                format!("Crédito de CBS: compras com crédito de {} × {} = {}.", brl(b.compras_credito), pct(p.cbs, 1), brl(cbs_credito)),
                format!("CBS por mês: {} − {} = {}.", brl(cbs_debito), brl(cbs_credito), brl(cbs)),
                if diferenca >= 0.0 {
                    format!("Contra o PIS/Cofins de hoje ({}): {} a mais por mês.", brl(hoje), brl(diferenca))
                } else {
                    format!("Contra o PIS/Cofins de hoje ({}): {} a menos por mês.", brl(hoje), brl(-diferenca))
                },
            ],
            premissas: vec![
                base_origem,
                format!("CBS de {} em {} (LC 214/2025, referência fixada pelo Senado); o IBS de {} fica fora da conta.", pct(p.cbs, 1), p.ano, pct(p.ibs, 1)),
                "Receita igual à de hoje; na prática a CBS é calculada por fora do preço, e o cliente empresa toma o crédito.".into(),
                premissa_compras(),
                ORIGEM_DA_DATA.into(),
            ],
        }),
    });
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    fn base(regime: &str, receita: f64, servicos: f64, compras: f64) -> Base {
        Base { regime: regime.into(), receita, servicos, compras_credito: compras, origem: "fevereiro de 2027".into(), parametros: Parametros::default() }
    }

    #[test]
    fn so_no_ultimo_mes_de_pis_cofins_e_fora_do_simples() {
        assert_eq!(mes_extenso("2026-12"), "dezembro de 2026");
        assert_eq!(mes_extenso("2027-03"), "março de 2027");
        assert!(aplica("2027-02", Some("lucro_presumido")));
        assert!(aplica("2027-02", Some("lucro_real")));
        assert!(!aplica("2027-02", Some("simples_nacional")));
        assert!(!aplica("2027-02", None));
        // o adiamento: dezembro e janeiro são meses comuns de PIS/Cofins
        assert!(!aplica("2026-12", Some("lucro_real")));
        assert!(!aplica("2027-01", Some("lucro_presumido")));
        assert!(!aplica("2027-03", Some("lucro_presumido")));
        assert_eq!(primeira_cbs(), "2027-03");
    }

    #[test]
    fn a_tela_diz_a_data_e_de_onde_ela_vem() {
        let v = itens(&base("lucro_real", 100_000.0, 50_000.0, 150_000.0));
        assert_eq!(v.iter().map(|i| i.titulo.as_str()).collect::<Vec<_>>(), vec![
            "Apurar o último PIS/Cofins (fevereiro de 2027)",
            "Levantar o saldo credor de PIS/Cofins em 28/02/2027",
            "Confirmar com o contador a retenção nas notas de serviço",
            "Preparar a CBS de março de 2027",
        ]);
        assert!(v[0].descricao.contains("STF em 21/12/2026") && v[0].descricao.contains("ainda pode mudar"));
        assert!(v[0].estimativa.as_ref().unwrap().premissas.iter().any(|p| p.contains("não tira o ICMS da base")));
        assert!(v[3].descricao.contains("inventário de 31/12/2026 e o de 28/02/2027"));
        assert!(v[2].descricao.contains("confirmar com o contador") && v[2].descricao.contains("não reduzir"));
        for i in &v {
            assert!(i.estimativa.as_ref().unwrap().premissas.iter().any(|p| p == ORIGEM_DA_DATA), "{}", i.chave);
            assert!(!format!("{} {}", i.titulo, i.descricao).to_lowercase().contains("dezembro"), "{}", i.descricao);
        }
    }

    #[test]
    fn presumido_de_servicos() {
        let v = itens(&base("lucro_presumido", 120_000.0, 120_000.0, 20_000.0));
        let chaves: Vec<&str> = v.iter().map(|i| i.chave).collect();
        assert_eq!(chaves, vec!["ultimo_pis_cofins", "retencao_servicos", "primeira_cbs"]);
        // 120.000 × 3,65% = 4.380
        let pc = v[0].estimativa.as_ref().unwrap();
        assert_eq!((pc.centavos, pc.legenda.as_str()), (438_000, "a recolher (estimativa)"));
        // a retenção que acaba: 120.000 × 3,65% = 4.380 por mês a menos retido
        assert_eq!(v[1].estimativa.as_ref().unwrap().centavos, 438_000);
        // CBS: 120.000 × 10,4% − 20.000 × 10,4% = 12.480 − 2.080 = 10.400
        let cbs = v[2].estimativa.as_ref().unwrap();
        assert_eq!(cbs.centavos, 1_040_000);
        assert_eq!(cbs.legenda, "de CBS por mês (estimativa), contra R$ 4.380,00 de PIS/Cofins hoje");
        assert!(cbs.passos.last().unwrap().contains("R$ 6.020,00 a mais por mês"), "{:?}", cbs.passos);
        assert_eq!(v[2].titulo, "Preparar a CBS de março de 2027");
    }

    #[test]
    fn real_com_credito_e_sem_servicos() {
        let v = itens(&base("lucro_real", 500_000.0, 0.0, 300_000.0));
        let chaves: Vec<&str> = v.iter().map(|i| i.chave).collect();
        assert_eq!(chaves, vec!["ultimo_pis_cofins", "saldo_credor", "primeira_cbs"]);
        // débito 46.250 − crédito 27.750 = 18.500
        assert_eq!(v[0].estimativa.as_ref().unwrap().centavos, 1_850_000);
        // o débito consome o crédito do mês: nada novo para o saldo (o acumulado vem da EFD)
        assert!(v[1].estimativa.is_none());
        // CBS 52.000 − 31.200 = 20.800, contra 18.500: 2.300 a mais
        let cbs = v[2].estimativa.as_ref().unwrap();
        assert_eq!(cbs.centavos, 2_080_000);
        assert!(cbs.passos.last().unwrap().contains("R$ 2.300,00 a mais"));
    }

    #[test]
    fn credito_maior_que_o_debito_vira_saldo() {
        let v = itens(&base("lucro_real", 100_000.0, 0.0, 150_000.0));
        let pc = v[0].estimativa.as_ref().unwrap();
        // 9.250 − 13.875 = −4.625
        assert_eq!((pc.centavos, pc.legenda.as_str()), (462_500, "de saldo credor no mês (estimativa)"));
        assert!(pc.passos.last().unwrap().contains("sobram R$ 4.625,00"));
        let saldo = v[1].estimativa.as_ref().unwrap();
        assert_eq!((v[1].chave, saldo.centavos), ("saldo_credor", 462_500));
        assert!(saldo.passos[2].contains("R$ 13.875,00 − R$ 9.250,00 = R$ 4.625,00"), "{:?}", saldo.passos);
        // CBS não fica negativa; o PIS/Cofins de hoje conta como zero
        let cbs = v.last().unwrap().estimativa.as_ref().unwrap();
        assert_eq!(cbs.centavos, 0);
        assert!(cbs.legenda.contains("contra R$ 0,00"));
    }
}
