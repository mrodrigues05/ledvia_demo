//! Transição da reforma no fechamento de dezembro de 2026: o último mês de PIS e
//! Cofins. Para clientes do Lucro Presumido e do Lucro Real, o checklist ganha
//! itens com o valor em jogo calculado aqui (sem I/O): o último PIS/Cofins, o
//! saldo credor que sobra, a retenção nas notas de serviço que cai em 2027 e a
//! CBS de janeiro contra o PIS/Cofins de hoje.
//!
//! São estimativas para o escritório planejar o fechamento; a apuração oficial é
//! a da EFD-Contribuições e, em 2027, a da CBS. Regras a conferir com um
//! especialista tributário (docs/piloto/regras-para-validar.md, item 27).

use serde::Serialize;

use crate::reforma::Parametros;
use crate::simples::{arred, brl, pct};

/// O último mês de apuração de PIS e Cofins (a CBS começa nos fatos geradores de jan/2027).
pub const ULTIMA_COMPETENCIA: &str = "2026-12";
/// PIS (0,65%) + Cofins (3%) no regime cumulativo (Lucro Presumido).
pub const CUMULATIVO: f64 = 0.0365;
/// PIS (1,65%) + Cofins (7,6%) no regime não cumulativo (Lucro Real).
pub const NAO_CUMULATIVO: f64 = 0.0925;
/// Das 4,65% retidas nos serviços a empresas (PIS 0,65%, Cofins 3%, CSLL 1%), a parte que acaba.
pub const RETENCAO_QUE_ACABA: f64 = 0.0365;

/// Os itens da transição valem só no fechamento de dezembro de 2026, para quem paga PIS/Cofins fora do Simples.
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
    /// De onde vêm os números: "dezembro de 2026" ou a média dos meses anteriores.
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
    let (pc, debito, credito, passos_pc) = pis_cofins(b);
    let mut out = Vec::new();

    // 1. o último PIS/Cofins
    let mut premissas = vec![base_origem.clone(), "Estimativa para planejar; o valor oficial é o da EFD-Contribuições de dezembro, a última.".into()];
    if real {
        premissas.push(premissa_compras());
    }
    out.push(ItemTransicao {
        chave: "ultimo_pis_cofins",
        titulo: "Apurar o último PIS/Cofins (dezembro de 2026)".into(),
        descricao: "Dezembro é o último mês de PIS e Cofins: apurar, gerar o DARF de janeiro e conferir a EFD-Contribuições de dezembro, a última.".into(),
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
            titulo: "Levantar o saldo credor de PIS/Cofins em 31/12/2026".into(),
            descricao: "Em 2027 não há mais PIS/Cofins para abater o saldo. Levantar o valor na EFD-Contribuições, com a origem de cada crédito, para a compensação ou o ressarcimento previstos na transição (LC 214/2025; conferir a regra com o especialista).".into(),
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
                premissas: vec![base_origem.clone(), premissa_compras()],
            }),
        });
    }

    // 3. a retenção nas notas de serviço
    if b.servicos > 0.0 {
        let menos = arred(b.servicos * RETENCAO_QUE_ACABA, 2);
        out.push(ItemTransicao {
            chave: "retencao_servicos",
            titulo: "Tirar PIS e Cofins da retenção nas notas de serviço de 2027".into(),
            descricao: "Nas notas de serviço a empresas, a retenção de 4,65% (PIS, Cofins e CSLL) cai para 1% (só a CSLL) a partir de janeiro. Ajustar o emissor de notas e avisar os clientes que retêm; ao pagar serviços, a empresa também deixa de reter PIS e Cofins.".into(),
            dia_util: 1,
            estimativa: Some(Estimativa {
                centavos: centavos(menos),
                legenda: "a menos retido por mês: mais caixa".into(),
                passos: vec![
                    format!("Receita de serviços do mês: {}.", brl(b.servicos)),
                    format!("Retenção que acaba: PIS 0,65% + Cofins 3% = {} × 3,65% = {} por mês.", brl(b.servicos), brl(menos)),
                    "Continuam: CSLL de 1% e IR de 1,5%, quando houver.".into(),
                ],
                premissas: vec![
                    base_origem.clone(),
                    "Considera todas as notas de serviço emitidas a empresas que retêm; serviço a pessoa física não tem retenção.".into(),
                    "Receita de serviços = categorias de receita com \"serviço\" no nome.".into(),
                ],
            }),
        });
    }

    // 4. a CBS de janeiro contra o PIS/Cofins de hoje
    let p = &b.parametros;
    let cbs_debito = arred(b.receita * p.cbs, 2);
    let cbs_credito = arred(b.compras_credito * p.cbs, 2);
    let cbs = arred((cbs_debito - cbs_credito).max(0.0), 2);
    let hoje = pc.max(0.0);
    let diferenca = arred(cbs - hoje, 2);
    out.push(ItemTransicao {
        chave: "cbs_janeiro",
        titulo: format!("Preparar a CBS de janeiro de {}", p.ano),
        descricao: format!(
            "A partir de janeiro, a CBS substitui PIS e Cofins, com crédito nas compras, e o IBS começa em {}. Atualizar o cadastro dos produtos e serviços, o emissor de notas (CBS e IBS destacados) e rever os preços com o cliente.",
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
            ],
        }),
    });
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    fn base(regime: &str, receita: f64, servicos: f64, compras: f64) -> Base {
        Base { regime: regime.into(), receita, servicos, compras_credito: compras, origem: "dezembro de 2026".into(), parametros: Parametros::default() }
    }

    #[test]
    fn so_em_dezembro_de_2026_e_fora_do_simples() {
        assert_eq!(mes_extenso("2026-12"), "dezembro de 2026");
        assert_eq!(mes_extenso("2027-03"), "março de 2027");
        assert!(aplica("2026-12", Some("lucro_presumido")));
        assert!(aplica("2026-12", Some("lucro_real")));
        assert!(!aplica("2026-12", Some("simples_nacional")));
        assert!(!aplica("2026-12", None));
        assert!(!aplica("2026-11", Some("lucro_real")));
        assert!(!aplica("2027-01", Some("lucro_presumido")));
    }

    #[test]
    fn presumido_de_servicos() {
        let v = itens(&base("lucro_presumido", 120_000.0, 120_000.0, 20_000.0));
        let chaves: Vec<&str> = v.iter().map(|i| i.chave).collect();
        assert_eq!(chaves, vec!["ultimo_pis_cofins", "retencao_servicos", "cbs_janeiro"]);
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
        assert_eq!(v[2].titulo, "Preparar a CBS de janeiro de 2027");
    }

    #[test]
    fn real_com_credito_e_sem_servicos() {
        let v = itens(&base("lucro_real", 500_000.0, 0.0, 300_000.0));
        let chaves: Vec<&str> = v.iter().map(|i| i.chave).collect();
        assert_eq!(chaves, vec!["ultimo_pis_cofins", "saldo_credor", "cbs_janeiro"]);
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
