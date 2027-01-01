//! "Quem é afetado": para cada regra que muda um valor em 2027 (as de [`crate::regras::POR_RESULTADO`]
//! e as que entram em vigor em 2027), quais clientes da carteira ela alcança e quanto muda em R$.
//!
//! A diferença é sempre o motor refazendo a mesma conta com e sem a mudança. Quando o motor não sabe
//! fazer um dos lados, o cliente aparece como afetado, com a diferença não calculada e o motivo.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::simples::{EstimativaDas, brl, mes_br, pct};
use crate::util::somar_meses;

/// Um caso de regra que a tela lista, afetando alguém ou não.
pub struct Caso {
    pub regra: u16,
    pub caso: &'static str,
    pub titulo: &'static str,
    pub mudanca: &'static str,
}

pub const CASOS: &[Caso] = &[
    Caso {
        regra: 19,
        caso: "janela_12m",
        titulo: "RBT12 de 2027: os 12 meses param um mês antes",
        mudanca: "Resolução CGSN 190/2026 (conferida no Diário Oficial): de 01/2027 em diante, o RBT12 soma os 12 meses anteriores ao mês anterior, e o 1º e o 2º mês de atividade usam a 1ª faixa. Até 12/2026, os 12 meses anteriores ao próprio mês.",
    },
    Caso {
        regra: 19,
        caso: "industria_anexo_i",
        titulo: "Indústria: Anexo II ou Anexo I a partir de 2027",
        mudanca: "As fontes discordam se a indústria passa do Anexo II para o Anexo I e desde quando. A conta oficial segue no Anexo II; aqui o motor refaz a conta no Anexo I.",
    },
    Caso {
        regra: 19,
        caso: "sexta_faixa",
        titulo: "6ª faixa com 0,1 ponto a menos em 2027 e 2028",
        mudanca: "Resolução CGSN 196/2026 (conferida no Diário Oficial; a 199/2026 só mexe nas tabelas de 2029 em diante): em 2027 e 2028 a alíquota nominal da 6ª faixa dos cinco anexos é 0,1 ponto menor, com a mesma parcela a deduzir. O DAS da Ledvia já usa essa tabela.",
    },
    Caso {
        regra: 44,
        caso: "devolucao",
        titulo: "Devolução de venda em 2027",
        mudanca: "Resolução CGSN 196/2026 (conferida no Diário Oficial, art. 144-C, § 2º, da Res. 140): em 2027, a devolução de uma venda de 2026 ajusta o período de 2026, e não o mês da devolução. Segue em aberto se a devolução lançada direto em Vendas abate o DAS.",
    },
    Caso {
        regra: 40,
        caso: "presumido_20",
        titulo: "Lucro Presumido: acréscimo de 20% na presunção",
        mudanca: "LC 239/2026: a receita acima de R$ 1.250.000,00 no trimestre tem a presunção aumentada em 20% (era 10% em 2026), no IRPJ desde janeiro de 2027 e na CSLL desde março.",
    },
];

/// O efeito de um caso num cliente.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Efeito {
    pub caso: &'static str,
    /// O motor fez as duas contas.
    pub calculada: bool,
    /// Valor com a mudança e sem ela, em centavos (só quando calculada).
    pub com_centavos: Option<i64>,
    pub sem_centavos: Option<i64>,
    /// com − sem: positivo, o cliente paga mais com a mudança.
    pub diferenca_centavos: Option<i64>,
    /// A conta resumida, com os números.
    pub conta: Vec<String>,
    /// Por que a diferença não foi calculada.
    pub motivo: Option<String>,
    /// A conta inteira de cada lado, para "ver a conta completa".
    pub passos_com: Vec<String>,
    pub passos_sem: Vec<String>,
}

impl Efeito {
    fn nao_calculada(caso: &'static str, conta: Vec<String>, motivo: String) -> Efeito {
        Efeito { caso, calculada: false, com_centavos: None, sem_centavos: None, diferenca_centavos: None, conta, motivo: Some(motivo), passos_com: Vec::new(), passos_sem: Vec::new() }
    }

    fn calculada(caso: &'static str, com: &EstimativaDas, sem: &EstimativaDas, mut conta: Vec<String>) -> Efeito {
        let (c, s) = (centavos(com.das_estimado), centavos(sem.das_estimado));
        conta.push(format!("Diferença = {} − {} = {}{}.", brl(com.das_estimado), brl(sem.das_estimado), if c > s { "+" } else { "" }, brl((c - s) as f64 / 100.0)));
        Efeito {
            caso,
            calculada: true,
            com_centavos: Some(c),
            sem_centavos: Some(s),
            diferenca_centavos: Some(c - s),
            conta,
            motivo: None,
            passos_com: com.passos.clone(),
            passos_sem: sem.passos.clone(),
        }
    }
}

fn centavos(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

fn resumo(e: &EstimativaDas) -> String {
    format!("RBT12 {}, Anexo {} faixa {}, alíquota efetiva {}: DAS = {} × {} = {}", brl(e.rbt12), e.anexo_aplicado, e.faixa, pct(e.aliquota_efetiva, 4), brl(e.receita_mes), pct(e.aliquota_efetiva, 4), brl(e.das_estimado))
}

/// Completa os meses que ainda não têm lançamento, depois do último lançado e até `ate`, com o valor
/// do último mês. Devolve o texto da suposição (vazio se nada foi completado).
pub fn completar(mapa: &mut BTreeMap<String, i64>, ate: &str) -> Option<String> {
    let (ultimo, valor) = mapa.iter().next_back().map(|(m, c)| (m.clone(), *c))?;
    let mut postos = Vec::new();
    let mut m = somar_meses(&ultimo, 1)?;
    while m.as_str() <= ate {
        mapa.insert(m.clone(), valor);
        postos.push(mes_br(&m));
        m = somar_meses(&m, 1)?;
    }
    if postos.is_empty() {
        return None;
    }
    Some(format!("Receita de {} ainda não lançada: suposta igual à de {} ({}), o último mês lançado. A suposição vale para as duas contas.", postos.join(" e "), mes_br(&ultimo), brl(valor as f64 / 100.0)))
}

/// A folha dos meses sem lançamento (de `ultimo` + 1 até `ate`) repete as linhas do último mês com folha.
pub fn completar_folha(folha: &mut Vec<(String, String, i64)>, ate: &str) {
    let Some(ultimo) = folha.iter().map(|(m, _, _)| m.clone()).max() else { return };
    let linhas: Vec<(String, i64)> = folha.iter().filter(|(m, _, _)| *m == ultimo).map(|(_, n, c)| (n.clone(), *c)).collect();
    let mut m = somar_meses(&ultimo, 1);
    while let Some(mes) = m.filter(|x| x.as_str() <= ate) {
        folha.extend(linhas.iter().map(|(n, c)| (mes.clone(), n.clone(), *c)));
        m = somar_meses(&mes, 1);
    }
}

/// Os efeitos no DAS de um cliente do Simples. `com` é a conta de hoje (regra de 2027); `sem_janela`,
/// a mesma conta com os 12 meses de até 12/2026; `anexo_i`, a conta da indústria no Anexo I.
pub fn do_das(
    com: Result<&EstimativaDas, &str>,
    sem_janela: Result<&EstimativaDas, &str>,
    anexo_i: Option<Result<&EstimativaDas, &str>>,
    suposicao: Option<&str>,
) -> Vec<Efeito> {
    let base: Vec<String> = suposicao.map(str::to_string).into_iter().collect();
    let com = match com {
        Ok(c) => c,
        Err(erro) => return vec![Efeito::nao_calculada("janela_12m", base, format!("O motor não fez a conta do DAS: {erro}"))],
    };
    let mut efeitos = Vec::new();
    match sem_janela {
        Ok(sem) if centavos(sem.das_estimado) != centavos(com.das_estimado) => {
            let mut conta = base.clone();
            conta.push(format!("Com a regra de 2027 (12 meses até {}): {}.", mes_br(&somar_meses(&com.competencia, -2).unwrap_or_default()), resumo(com)));
            conta.push(format!("Sem a regra (12 meses até {}): {}.", mes_br(&somar_meses(&com.competencia, -1).unwrap_or_default()), resumo(sem)));
            efeitos.push(Efeito::calculada("janela_12m", com, sem, conta));
        }
        Ok(_) => {}
        Err(erro) => efeitos.push(Efeito::nao_calculada("janela_12m", base.clone(), format!("O motor não fez a conta sem a regra de 2027: {erro}"))),
    }
    match anexo_i {
        Some(Ok(i)) => {
            let mut conta = base.clone();
            conta.push(format!("Se passar ao Anexo I: {}.", resumo(i)));
            conta.push(format!("Seguindo no Anexo II (a conta de hoje): {}.", resumo(com)));
            efeitos.push(Efeito::calculada("industria_anexo_i", i, com, conta));
        }
        Some(Err(erro)) => efeitos.push(Efeito::nao_calculada("industria_anexo_i", base.clone(), format!("O motor não fez a conta no Anexo I: {erro}"))),
        None => {}
    }
    if com.faixa == 6 && com.regras_afetadas.contains(&19) && crate::simples::sexta_faixa_menor(&com.competencia) {
        // a conta de hoje já usa a nominal 0,1 ponto menor (Res. CGSN 196/2026); o lado "sem a
        // mudança" é a tabela de 2026, com a mesma parcela: 0,1 ponto a mais na efetiva
        let mut sem = com.clone();
        sem.aliquota_efetiva = com.aliquota_efetiva + 0.001;
        sem.das_estimado = ((com.das_estimado * 100.0).round() + (com.receita_mes * 100.0 / 1000.0).round()) / 100.0;
        sem.passos.push(format!("Com a tabela de 2026 (nominal 0,1 ponto maior, mesma parcela a deduzir): {} + 0,1% de {} = {}.", brl(com.das_estimado), brl(com.receita_mes), brl(sem.das_estimado)));
        let mut conta = base.clone();
        conta.push(format!("Com a tabela de 2027 e 2028 (Resolução CGSN 196/2026, 6ª faixa 0,1 ponto menor): {}.", resumo(com)));
        conta.push(format!("Com a tabela de 2026: {}.", resumo(&sem)));
        efeitos.push(Efeito::calculada("sexta_faixa", com, &sem, conta));
    }
    if com.regras_afetadas.contains(&44) {
        let mut conta = base;
        conta.push(format!("Há devolução de venda lançada no mês ou nos 12 meses do RBT12 (devoluções do mês: {}).", brl(com.devolucoes_mes)));
        efeitos.push(Efeito::nao_calculada(
            "devolucao",
            conta,
            "O motor não sabe de qual venda é cada devolução (de 2026 ou de 2027), e a devolução do mês ainda não foi lançada. Sem isso não há o lado \"com a mudança\"; e se a devolução lançada em Vendas abate o DAS é pergunta aberta ao contador.".into(),
        ));
    }
    efeitos
}

/// O efeito do acréscimo de 20% num cliente do Lucro Presumido, pelos 3 últimos meses lançados
/// (mês, receita bruta em centavos). Só alcança quem passa de R$ 1.250.000,00 no trimestre.
pub fn do_presumido(ultimos_3: &[(String, i64)]) -> Option<Efeito> {
    let total: i64 = ultimos_3.iter().map(|(_, c)| c).sum();
    let limite = crate::presumido::LIMITE_TRIMESTRE;
    if total <= limite || ultimos_3.is_empty() {
        return None;
    }
    let meses = ultimos_3.iter().map(|(m, _)| mes_br(m)).collect::<Vec<_>>().join(", ");
    let conta = vec![
        format!("Receita bruta dos últimos 3 meses lançados ({meses}) = {}.", brl(total as f64 / 100.0)),
        format!("Passa de {} no trimestre em {}: essa parte tem o acréscimo na presunção.", brl(limite as f64 / 100.0), brl((total - limite) as f64 / 100.0)),
    ];
    Some(Efeito::nao_calculada(
        "presumido_20",
        conta,
        "O motor aplica o acréscimo do ano da competência (20% em 2027) e não tem a conta de 2027 com os 10% de 2026 para comparar. A receita de 2027 também ainda não foi lançada.".into(),
    ))
}

#[derive(Debug, Clone, Serialize)]
pub struct Afetado {
    pub cliente_id: i64,
    pub nome: String,
    pub efeito: Efeito,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegraAfetados {
    pub regra: u16,
    pub caso: &'static str,
    pub titulo: &'static str,
    pub mudanca: &'static str,
    pub afetados: Vec<Afetado>,
    /// Soma das diferenças calculadas, em centavos.
    pub soma_centavos: i64,
    pub nao_calculados: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Painel {
    pub competencia: String,
    pub clientes_olhados: usize,
    pub regras: Vec<RegraAfetados>,
}

/// Junta os efeitos de cada cliente por caso, na ordem de [`CASOS`]: os de maior diferença primeiro
/// e os não calculados no fim.
pub fn agrupar(competencia: &str, clientes: Vec<(i64, String, Vec<Efeito>)>) -> Painel {
    let clientes_olhados = clientes.len();
    let mut por_caso: BTreeMap<&str, Vec<Afetado>> = BTreeMap::new();
    for (cliente_id, nome, efeitos) in clientes {
        for efeito in efeitos {
            por_caso.entry(efeito.caso).or_default().push(Afetado { cliente_id, nome: nome.clone(), efeito });
        }
    }
    let regras = CASOS
        .iter()
        .map(|c| {
            let mut afetados = por_caso.remove(c.caso).unwrap_or_default();
            afetados.sort_by_key(|a| (a.efeito.diferenca_centavos.is_none(), std::cmp::Reverse(a.efeito.diferenca_centavos.map(i64::abs))));
            let soma_centavos = afetados.iter().filter_map(|a| a.efeito.diferenca_centavos).sum();
            let nao_calculados = afetados.iter().filter(|a| !a.efeito.calculada).count();
            RegraAfetados { regra: c.regra, caso: c.caso, titulo: c.titulo, mudanca: c.mudanca, afetados, soma_centavos, nao_calculados }
        })
        .collect();
    Painel { competencia: competencia.to_string(), clientes_olhados, regras }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::simples::{InsumosDas, calcular, calcular_regra};

    fn insumos<'a>(comp: &'a str, anexo: &'a str, meses: &'a [(String, i64)], mes_c: i64) -> InsumosDas<'a> {
        InsumosDas {
            competencia: comp,
            anexo: Some(anexo),
            regime: Some("simples_nacional"),
            receitas_12m_c: meses,
            receita_mes_c: mes_c,
            devolucoes_12m_c: &[],
            devolucao_mes_c: 0,
            meses_anteriores_c: &[],
            primeira_receita: Some("2020-01"),
            abertura: None,
            folha: None,
        }
    }

    #[test]
    fn os_casos_sao_das_regras_por_resultado_ou_de_2027() {
        let por_resultado: Vec<u16> = crate::regras::POR_RESULTADO.iter().map(|(n, _)| *n).collect();
        for (n, _) in crate::regras::POR_RESULTADO {
            assert!(CASOS.iter().any(|c| c.regra == *n), "regra {n} por resultado sem caso");
        }
        for c in CASOS {
            let r = crate::regras::regras().iter().find(|r| r.numero == c.regra).expect("regra no cadastro");
            assert!(por_resultado.contains(&c.regra) || r.vale_ate.as_deref().is_some_and(|v| v.starts_with("2027")), "regra {}", c.regra);
        }
    }

    #[test]
    fn completar_repete_o_ultimo_mes_e_diz_isso() {
        let mut m: BTreeMap<String, i64> = [("2026-10".to_string(), 100), ("2026-11".to_string(), 200)].into();
        let t = completar(&mut m, "2027-01").unwrap();
        assert_eq!(m.get("2026-12"), Some(&200));
        assert_eq!(m.get("2027-01"), Some(&200));
        assert!(t.contains("12/2026 e 01/2027") && t.contains("11/2026") && t.contains("R$ 2,00"), "{t}");
        assert_eq!(completar(&mut m, "2027-01"), None);
        let mut f = vec![("2026-11".to_string(), "Salários".to_string(), 50)];
        completar_folha(&mut f, "2027-01");
        assert_eq!(f.len(), 3);
    }

    #[test]
    fn janela_de_2027_a_diferenca_e_o_motor_refazendo_a_conta() {
        // dez/2025 a nov/2026 com R$ 10 mil por mês; dez/2026 com R$ 400 mil
        let mut nova: Vec<(String, i64)> = (0..12).map(|k| (somar_meses("2025-12", k).unwrap(), 1_000_000)).collect();
        let com = calcular(&insumos("2027-01", "I", &nova, 1_000_000)).unwrap();
        nova.remove(0);
        nova.push(("2026-12".into(), 40_000_000));
        let sem = calcular_regra(&insumos("2027-01", "I", &nova, 1_000_000), false).unwrap();
        assert_eq!(sem.rbt12, 11.0 * 10_000.0 + 400_000.0);
        assert!(sem.passos.iter().any(|p| p.contains("sem a regra de 2027")));
        let e = do_das(Ok(&com), Ok(&sem), None, None);
        assert_eq!(e.len(), 1);
        let j = &e[0];
        assert_eq!(j.diferenca_centavos, Some(centavos(com.das_estimado) - centavos(sem.das_estimado)));
        assert!(j.diferenca_centavos.unwrap() < 0, "RBT12 menor com a regra nova: paga menos");
        assert!(j.conta.last().unwrap().starts_with("Diferença = "), "{:?}", j.conta);
        // mesma conta dos dois lados: não é afetado
        assert!(do_das(Ok(&com), Ok(&com), None, None).is_empty());
    }

    #[test]
    fn sem_o_outro_lado_fica_afetado_com_o_motivo() {
        // 03/2027: a 6ª faixa menor começa aqui (Res. CGSN 200/2026 suspende janeiro e fevereiro)
        let meses: Vec<(String, i64)> = (0..12).map(|k| (somar_meses("2026-02", k).unwrap(), 35_000_000)).collect();
        let com = calcular(&insumos("2027-03", "I", &meses, 35_000_000)).unwrap();
        assert_eq!(com.faixa, 6);
        let e = do_das(Ok(&com), Ok(&com), None, None);
        assert_eq!(e[0].caso, "sexta_faixa");
        // Res. CGSN 196/2026: a conta de hoje já tem a 6ª faixa menor; a diferença é 0,1% da receita
        assert!(e[0].calculada && e[0].diferenca_centavos == Some(-35_000), "{:?}", e[0]);
        assert_eq!(do_das(Err("informe o anexo"), Err("x"), None, None)[0].motivo.as_deref(), Some("O motor não fez a conta do DAS: informe o anexo"));
        assert!(do_presumido(&[("2026-11".into(), 40_000_000)]).is_none());
        let p = do_presumido(&[("2026-09".into(), 50_000_000), ("2026-10".into(), 50_000_000), ("2026-11".into(), 50_000_000)]).unwrap();
        assert!(!p.calculada && p.conta[1].contains("R$ 250.000,00"), "{:?}", p.conta);
    }

    #[test]
    fn agrupar_segue_os_casos_e_ordena_pela_diferenca() {
        let ef = |d: Option<i64>| Efeito { diferenca_centavos: d, calculada: d.is_some(), ..Efeito::nao_calculada("janela_12m", vec![], String::new()) };
        let p = agrupar("2027-01", vec![(1, "A".into(), vec![ef(Some(-50))]), (2, "B".into(), vec![ef(None)]), (3, "C".into(), vec![ef(Some(300))])]);
        assert_eq!(p.regras.len(), CASOS.len());
        let j = &p.regras[0];
        assert_eq!(j.afetados.iter().map(|a| a.cliente_id).collect::<Vec<_>>(), [3, 1, 2]);
        assert_eq!((j.soma_centavos, j.nao_calculados), (250, 1));
    }
}
