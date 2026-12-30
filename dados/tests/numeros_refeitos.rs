//! Empresas fictícias difíceis: cada número mostrado é refeito por outro caminho
//! (soma direta dos lançamentos gerados aqui) e comparado ao centavo.

use std::collections::HashMap;
use std::io::Cursor;

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use chrono::NaiveDate;
use dados::diario::Periodo;
use dados::relatorio::{Relatorio, base};
use sqlx::SqlitePool;

/// Sorteio repetível (xorshift): o mesmo número de empresa dá sempre a mesma empresa.
struct Sorteio(u64);
impl Sorteio {
    fn ate(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

#[derive(Clone, Debug)]
struct L {
    receita: bool,
    centavos: i64,
    data: String,
    pago: Option<String>,
    status: &'static str,
    /// (nome, grupo)
    conta: Option<(&'static str, &'static str)>,
}

const CONTAS: [(&str, &str); 13] = [
    ("Juros", "despesas_financeiras"),
    ("Vendas", "receita_bruta"),
    ("Serviços \"extra\" <b>", "receita_bruta"),
    ("Devolução", "deducoes"),
    ("DAS", "deducoes"),
    ("Insumos", "custos"),
    ("Salários", "custos"),
    ("Aluguel", "despesas_operacionais"),
    ("=1+1", "despesas_operacionais"),
    ("Tarifas", "despesas_financeiras"),
    ("Rendimentos", "receitas_financeiras"),
    ("Transferência entre contas", "nao_operacional"),
    ("Conta @nova", "nao_classificado"),
];

async fn banco() -> (SqlitePool, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    (dados::conectar(&format!("sqlite://{}?mode=rwc", d.path().join("t.db").display())).await.unwrap(), d)
}

async fn gravar(pool: &SqlitePool, nome: &str, ls: &[L]) -> i64 {
    let c = dados::pipeline::criar_cliente(pool, nome, None, None, None).await.unwrap().id;
    let f: i64 = sqlx::query_scalar("INSERT INTO fontes (cliente_id, tipo, nome) VALUES (?, 'planilha', 'P') RETURNING id").bind(c).fetch_one(pool).await.unwrap();
    let mut ids: HashMap<(String, bool), i64> = HashMap::new();
    let mut tx = pool.begin().await.unwrap();
    for (i, l) in ls.iter().enumerate() {
        let cat = match l.conta {
            None => None,
            Some((n, g)) => Some(match ids.get(&(n.to_string(), l.receita)) {
                Some(id) => *id,
                None => {
                    let id: i64 = sqlx::query_scalar("INSERT INTO categorias (cliente_id, nome, tipo, grupo_dre, grupo_dre_manual, fonte_id, id_externo) VALUES (?, ?, ?, ?, 1, ?, ?) RETURNING id")
                        .bind(c).bind(n).bind(if l.receita { "receita" } else { "despesa" }).bind(g).bind(f).bind(format!("{n}{}", l.receita)).fetch_one(&mut *tx).await.unwrap();
                    ids.insert((n.to_string(), l.receita), id);
                    id
                }
            }),
        };
        sqlx::query("INSERT INTO lancamentos (cliente_id, tipo, descricao, valor, data_competencia, data_vencimento, data_pagamento, status, categoria_id, fonte_id, id_externo) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(c).bind(if l.receita { "receita" } else { "despesa" }).bind(["=1+1", "+x", "@y", "<b>&", "Pão \"é\""][i % 5]).bind(l.centavos as f64 / 100.0)
            .bind(&l.data).bind(&l.data).bind(&l.pago).bind(l.status).bind(cat).bind(f).bind(i.to_string()).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    c
}

fn soma(ls: &[L], comp: &str, f: impl Fn(&L) -> bool) -> i64 {
    ls.iter().filter(|l| l.status != "cancelado" && l.data.starts_with(comp) && l.conta.is_none_or(|c| c.1 != "nao_operacional") && f(l)).map(|l| l.centavos).sum()
}

fn c(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

fn abrir(b: Vec<u8>) -> Xlsx<Cursor<Vec<u8>>> {
    open_workbook_from_rs(Cursor::new(b)).unwrap()
}

/// Todo "R$ ..." de um texto, em centavos.
fn reais(t: &str) -> Vec<i64> {
    let mut v = vec![];
    let mut resto = t;
    while let Some(p) = resto.find("R$ ") {
        let neg = resto[..p].ends_with('−') || resto[..p].ends_with('-');
        let n: String = resto[p + 3..].chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
        let d: String = n.trim_end_matches(['.', ',']).chars().filter(char::is_ascii_digit).collect();
        v.push(if neg { -1 } else { 1 } * d.parse::<i64>().unwrap_or(0));
        resto = &resto[p + 3..];
    }
    v
}

async fn conferir(pool: &SqlitePool, id: i64, ls: &[L], comp: &str, hoje: NaiveDate, erros: &mut Vec<String>) {
    let antes = dados::util::competencia_anterior(comp).unwrap();
    let res = |m: &str| soma(ls, m, |l| l.receita) - soma(ls, m, |l| !l.receita);
    let onde = format!("cliente {id} {comp}");
    let mut igual = |o: &str, a: i64, b: i64| {
        if a != b {
            erros.push(format!("{onde}: {o}: mostrado {a}, refeito {b}"));
        }
    };
    let m = dados::metricas::fechamento(pool, id, comp).await.unwrap();
    igual("receita", c(m.receita), soma(ls, comp, |l| l.receita));
    igual("despesa", c(m.despesa), soma(ls, comp, |l| !l.receita));
    igual("resultado", c(m.resultado), res(comp));
    // cada linha da DRE é líquida: o estorno abate a conta
    let naturais = ["receita_bruta", "receitas_financeiras", "outras_receitas", "nao_classificado_receita"];
    let mut total = (0, 0);
    for d in &m.dre {
        let positivo = naturais.contains(&d.grupo.as_str());
        let do_grupo = |l: &L| match l.conta.map_or("nao_classificado", |c| c.1) {
            "nao_classificado" => d.grupo == if l.receita { "nao_classificado_receita" } else { "nao_classificado_despesa" },
            g => g == d.grupo,
        };
        let v = |m: &str| soma(ls, m, |l| do_grupo(l) && l.receita == positivo) - soma(ls, m, |l| do_grupo(l) && l.receita != positivo);
        igual(&format!("DRE {}", d.grupo), c(d.valor), v(comp));
        igual(&format!("DRE {} anterior", d.grupo), c(d.anterior), v(&antes));
        total.0 += if positivo { c(d.valor) } else { -c(d.valor) };
        total.1 += if positivo { c(d.anterior) } else { -c(d.anterior) };
        let r = dados::recibo::recibo(pool, id, comp, &d.grupo, 1000).await.unwrap().unwrap();
        igual(&format!("recibo {}", d.grupo), c(r.total), c(d.valor));
        igual(&format!("recibo {} confere", d.grupo), r.confere as i64, 1);
    }
    igual("soma das linhas da DRE", total.0, res(comp));
    igual("soma das linhas da DRE do mês anterior", total.1, res(&antes));
    let caixa = |rec: bool| ls.iter().filter(|l| l.status == "quitado" && l.receita == rec && l.pago.as_deref().is_some_and(|p| p.starts_with(comp))).map(|l| l.centavos).sum::<i64>();
    // o que foi de uma conta da empresa para outra não é entrada nem saída (vale até onde as duas pontas aparecem)
    let transf = |rec: bool| ls.iter().filter(|l| l.status == "quitado" && l.receita == rec && l.conta.is_some_and(|c| c == ("Transferência entre contas", "nao_operacional")) && l.pago.as_deref().is_some_and(|p| p.starts_with(comp))).map(|l| l.centavos).sum::<i64>();
    let entre_contas = transf(true).min(transf(false));
    igual("entradas", c(m.caixa.entradas), caixa(true) - entre_contas);
    igual("saídas", c(m.caixa.saidas), caixa(false) - entre_contas);
    igual("saldo", c(m.caixa.saldo), caixa(true) - caixa(false));
    let fim = dados::util::fim_do_mes(comp).unwrap().min(chrono::Local::now().date_naive()).to_string();
    let venc = |rec: bool| ls.iter().filter(|l| l.receita == rec && l.status != "cancelado" && l.data[..10] < *fim && l.pago.as_deref().is_none_or(|p| p[..10] > *fim)).map(|l| l.centavos).sum::<i64>();
    igual("a receber vencido", c(m.a_receber_vencido.valor), venc(true));
    igual("a pagar vencido", c(m.a_pagar_vencido.valor), venc(false));

    let b = base(pool, id, comp).await.unwrap().unwrap();
    igual("causas", c(b.por_que.resultado_atual), res(comp));
    igual("causas do anterior", c(b.por_que.resultado_anterior), res(&antes));
    igual("Σ causas", b.por_que.causas.iter().map(|x| c(x.efeito)).sum(), res(comp) - res(&antes));
    let p = dados::recibo::ponte(pool, id, comp).await.unwrap().unwrap();
    igual("Σ ponte", p.passos.iter().map(|x| c(x.efeito)).sum(), res(comp) - res(&antes));

    // ---- contabilidade: o movimento de cada grupo no balancete é a linha da DRE
    let ct = dados::contabil::resumo(pool, id).await.unwrap().unwrap();
    let bal = ct.contabilidade.balancete(comp, comp, &ct.livro).unwrap();
    igual("balancete: resultado", c(bal.resultado), res(comp));
    // as contas do balancete fecham; os avisos de trabalho (transferência e pagamento sem conta bancária) são esperados aqui
    let aviso = ["Movimentos fora do resultado", "Pagamentos com conta bancária"];
    igual("balancete: conferências", bal.conferencias.iter().filter(|x| !x.ok && !aviso.iter().any(|a| x.nome.starts_with(a))).count() as i64, 0);
    for (codigo, grupo, credora) in [
        ("3.1", "receita_bruta", true), ("3.2", "deducoes", false), ("3.3", "receitas_financeiras", true), ("3.9", "nao_classificado_receita", true),
        ("4.1", "custos", false), ("4.2", "despesas_operacionais", false), ("4.3", "despesas_financeiras", false), ("4.9", "nao_classificado_despesa", false),
    ] {
        let mov = bal.linhas.iter().find(|l| l.codigo == codigo).map_or(0, |l| if credora { c(l.creditos) - c(l.debitos) } else { c(l.debitos) - c(l.creditos) });
        igual(&format!("balancete {codigo} × DRE"), mov, m.dre.iter().find(|d| d.grupo == grupo).map_or(0, |d| c(d.valor)));
    }

    // ---- planejamento e motor da página usam a mesma DRE
    let livro = dados::livro::exportar(pool, id).await.unwrap().unwrap();
    for (g, v) in livro.dre_mes(comp) {
        igual(&format!("motor da página: {g}"), c(v), m.dre.iter().find(|d| d.grupo == g).map_or(0, |d| c(d.valor)));
    }

    // ---- aprovar agora e comparar com a base: nada mudou
    let gravado = serde_json::to_value(&m).unwrap();
    let hoje_na_base = dados::metricas::base_por_mes(pool, id, None).await.unwrap().remove(comp).unwrap_or_default();
    for (o, b) in [("servidor", hoje_na_base), ("motor da página", livro.base_do_mes(comp))] {
        let mudou = b.mudou_depois(&gravado);
        igual(&format!("mudou depois, sem nada mudar ({o})"), (mudou.dre || mudou.caixa) as i64, 0);
    }

    // ---- o caixa da página e o da consulta do assistente
    let r = livro.fechamento(comp, &hoje.to_string());
    igual("motor da página: entradas", c(r.caixa.entradas), c(m.caixa.entradas));
    igual("motor da página: saídas", c(r.caixa.saidas), c(m.caixa.saidas));
    let v: Option<(f64, f64, f64)> = sqlx::query_as("SELECT entradas, saidas, saldo FROM vw_fluxo_caixa_mensal WHERE cliente_id = ? AND mes = ?").bind(id).bind(comp).fetch_optional(pool).await.unwrap();
    let v = v.unwrap_or_default();
    igual("consulta do assistente: entradas", c(v.0), c(m.caixa.entradas));
    igual("consulta do assistente: saídas", c(v.1), c(m.caixa.saidas));
    igual("consulta do assistente: saldo", c(v.2), c(m.caixa.saldo));

    // ---- Excel
    let explicacao = motor::explicacao::explicacao_por_regras("=1+1 & <b>\"", &m);
    let rel = Relatorio { escritorio: "Escritório \"A\" <b>".into(), logo: None, cliente: "=1+1 & <b>\"".into(), cnpj: None, revisado: None, metricas: m.clone(), explicacao, base: b, pacote: None };
    let mut x = abrir(rel.xlsx().unwrap());
    let dre = x.worksheet_range("DRE").unwrap();
    let (mut a, mut z, mut fim_a, mut fim_z) = (0, 0, 0, 0);
    for l in 5..=dre.end().unwrap().0 {
        let n = |col| match dre.get_value((l, col)) {
            Some(Data::Float(v)) => c(*v),
            _ => 0,
        };
        match (dre.get_value((l, 0)), dre.get_value((l, 1))) {
            (Some(Data::String(r)), _) if r == "Resultado" => (fim_a, fim_z) = (n(2), n(3)),
            (_, Some(Data::String(s))) => {
                let k = if s == "soma" { 1 } else { -1 };
                a += k * n(2);
                z += k * n(3);
            }
            _ => {}
        }
    }
    igual("Excel DRE soma", a, res(comp));
    igual("Excel DRE soma anterior", z, res(&antes));
    igual("Excel DRE total", fim_a, res(comp));
    igual("Excel DRE total anterior", fim_z, res(&antes));
    let la = x.worksheet_range("Lançamentos").unwrap();
    let (mut r, mut d, mut n) = (0, 0, 0);
    for l in 5..=la.end().unwrap().0 {
        if matches!(la.get_value((l, 0)), Some(Data::String(s)) if s == "Total") {
            igual("Excel Lançamentos receita", c(la.get_value((l, 5)).unwrap().to_string().parse().unwrap()), r);
            igual("Excel Lançamentos despesa", c(la.get_value((l, 6)).unwrap().to_string().parse().unwrap()), d);
            igual("Excel diferença", c(la.get_value((l + 3, 6)).unwrap().to_string().parse().unwrap()), 0);
            break;
        }
        if let Some(Data::Float(v)) = la.get_value((l, 5)) {
            r += c(*v);
            n += 1;
        }
        if let Some(Data::Float(v)) = la.get_value((l, 6)) {
            d += c(*v);
            n += 1;
        }
    }
    igual("Excel receita", r, soma(ls, comp, |l| l.receita));
    igual("Excel despesa", d, soma(ls, comp, |l| !l.receita));
    igual("Excel quantidade", n, ls.iter().filter(|l| l.status != "cancelado" && l.data.starts_with(comp) && l.conta.is_none_or(|c| c.1 != "nao_operacional")).count() as i64);

    // ---- por dia
    let mut finais = vec![];
    for per in [Periodo::Dia, Periodo::Semana, Periodo::Quinzena, Periodo::Mes] {
        let Some(r) = dados::diario::resultado(pool, id, comp, hoje, per).await.unwrap() else { continue };
        let t = r.total;
        igual("dia: total", t.resultado, t.receita - t.custo_variavel - t.custo_fixo - t.fora_do_padrao - t.imposto);
        igual("dia: Σ períodos", r.periodos.iter().map(|p| p.valores.resultado).sum(), t.resultado);
        igual("dia: último acumulado", r.periodos.last().map_or(0, |p| p.acumulado), t.resultado);
        for p in &r.periodos {
            let v = p.valores;
            igual("dia: período", v.resultado, v.receita - v.custo_variavel - v.custo_fixo - v.fora_do_padrao - v.imposto);
        }
        igual("dia: Σ fixos", r.custos_fixos.iter().map(|f| f.usado).sum(), t.custo_fixo);
        igual("dia: Σ fora", r.fora_do_padrao.iter().map(|f| f.valor).sum(), t.fora_do_padrao);
        if r.situacao == "completo" {
            igual("dia: mês completo é a DRE", t.resultado, res(comp));
            // receita em conta de gasto (estorno) abate o gasto; o resto é a "Receita do mês"
            let gasto = ["deducoes", "custos", "despesas_operacionais", "despesas_financeiras", "impostos_sobre_lucro", "outras_despesas"];
            igual("dia: receita sem os estornos", t.receita, soma(ls, comp, |l| l.receita && l.conta.is_none_or(|c| !gasto.contains(&c.1))));
            igual("dia: mês pago ⇔ sem prejuízo", (r.equilibrio.estado == "ja_se_pagou") as i64, (r.equilibrio.a_cobrir > 0 && t.resultado >= 0) as i64);
        }
        if !r.previa {
            igual("dia: sem prévia só aprovado", 0, 1);
        }
        if let Some(pr) = &r.projecao {
            igual("projeção", pr.resultado, t.resultado);
            igual("faixa", (pr.minimo.unwrap_or(pr.resultado) <= pr.resultado && pr.resultado <= pr.maximo.unwrap_or(pr.resultado)) as i64, 1);
            for te in &pr.testes {
                igual(&format!("teste {}", te.competencia), te.realizado, res(&te.competencia));
                igual("erro", te.erro, te.realizado - te.projetado);
            }
        }
        if let Some(mu) = &r.mudanca {
            igual("mudança", mu.causas.iter().map(|x| x.efeito).sum(), mu.variacao);
        }
        // a conta escrita fecha: a − b − c − d − e = total
        for k in r.contas.iter().filter(|k| matches!(k.chave, "acumulado" | "resultado")) {
            let v = reais(&k.passos[0]);
            igual(&format!("conta escrita de {}", k.chave), v[5], v[0] - v[1] - v[2] - v[3] - v[4]);
            igual(&format!("conta de {}", k.chave), v[5], k.valor);
        }
        let texto = serde_json::to_string(&r).unwrap();
        igual("texto quebrado", ["NaN", "inf", "−R$ 0,00", "-R$ 0,00"].iter().filter(|x| texto.contains(**x)).count() as i64, 0);
        finais.push((t.resultado, r.equilibrio.data.clone()));
    }
    igual("períodos iguais", finais.windows(2).filter(|w| w[0] != w[1]).count() as i64, 0);

    // ---- avisos e resumo de revisão não quebram, e nenhum aviso tem valor negativo
    let a = dados::avisos_mes::do_cliente(pool, id, hoje).await.unwrap();
    igual("avisos com valor ruim", a.avisos.iter().filter(|x| x.centavos <= 0).count() as i64, 0);
    // ---- aprovação com pendências: o valor sem grupo é o da linha da DRE
    let p = dados::aprovacao::pendencias(pool, id, comp, hoje.and_hms_opt(12, 0, 0).unwrap()).await.unwrap();
    for (titulo, receita) in [("Receita sem grupo da DRE", true), ("Despesa sem grupo da DRE", false)] {
        let mostrado: i64 = p.itens.iter().filter(|i| i.titulo == titulo).map(|i| i.centavos).sum();
        igual(titulo, mostrado, soma(ls, comp, |l| l.receita == receita && l.conta.is_none_or(|c| c.1 == "nao_classificado")));
    }
    let vazio = !ls.iter().any(|l| l.status != "cancelado" && l.data.starts_with(comp));
    igual("pendência de mês sem lançamento", p.itens.iter().any(|i| i.origem == "sem_lancamento") as i64, vazio as i64);
    let rv = dados::revisao::resumo(pool, id, comp, hoje.and_hms_opt(12, 0, 0).unwrap()).await.unwrap();
    igual("revisão com valor negativo", [&rv.decidi, &rv.supus, &rv.olhe].iter().flat_map(|l| &l.partes).filter(|p| p.centavos < 0).count() as i64, 0);
}

fn empresa(s: &mut Sorteio, tipo: u64) -> Vec<L> {
    let mut v = vec![];
    // 12 meses que passam pela virada do ano e por 29/02/2028
    for k in 0..12 {
        let comp = dados::util::somar_meses("2027-04", k).unwrap();
        let comp = if tipo.is_multiple_of(2) { dados::util::somar_meses("2027-06", k).unwrap() } else { comp };
        if tipo % 7 == 3 && s.ate(3) == 0 {
            continue; // mês sem lançamento
        }
        let ultimo = dados::util::fim_do_mes(&comp).unwrap().format("%d").to_string().parse::<u64>().unwrap();
        for _ in 0..s.ate(25) + 1 {
            let conta = if s.ate(12) == 0 { None } else { Some(CONTAS[s.ate(CONTAS.len() as u64) as usize]) };
            let natural = conta.is_none_or(|c| matches!(c.1, "receita_bruta" | "receitas_financeiras") || (c.1.starts_with("nao_") && s.0.is_multiple_of(2)));
            let mut receita = if s.ate(8) == 0 { !natural } else { natural };
            match tipo % 7 {
                1 => receita = true,
                2 => receita = false,
                _ => {}
            }
            // conta de mesmo nome dos dois lados: juros recebidos e juros pagos têm grupos diferentes
            let conta = conta.map(|c| if c.0 == "Juros" && receita { ("Juros", "receitas_financeiras") } else { c });
            let dia = if s.ate(6) == 0 { ultimo } else { s.ate(ultimo) + 1 };
            let centavos = match tipo % 5 {
                0 => s.ate(10) as i64 + 1,
                1 => s.ate(9_000_000_000_000) as i64 + 1,
                _ => s.ate(3_000_000) as i64 + 1,
            };
            let hora = if s.ate(10) == 0 { "T23:59:59" } else { "" };
            let status = if tipo % 7 == 4 { "cancelado" } else { ["quitado", "quitado", "quitado", "aberto", "cancelado"][s.ate(5) as usize] };
            let data = format!("{comp}-{dia:02}{hora}");
            v.push(L { receita, centavos, pago: (status == "quitado").then(|| data.clone()), data, status, conta });
        }
    }
    v
}

#[tokio::test]
async fn cada_numero_refeito_por_outro_caminho() {
    let (pool, _d) = banco().await;
    let mut erros = vec![];
    let n: u64 = std::env::var("P8_EMPRESAS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    for t in 0..n {
        let mut s = Sorteio(0x9E37_79B9_7F4A_7C15 ^ (t + 1).wrapping_mul(0xD134_2543_DE82_EF95));
        let ls = empresa(&mut s, t);
        let id = gravar(&pool, &format!("Empresa {t}"), &ls).await;
        for comp in ["2027-12", "2028-01", "2028-02", "2028-03"] {
            for hoje in ["2028-02-29", "2028-06-10"] {
                conferir(&pool, id, &ls, comp, NaiveDate::parse_from_str(hoje, "%Y-%m-%d").unwrap(), &mut erros).await;
            }
        }
    }
    assert!(erros.is_empty(), "{} diferenças:\n{}", erros.len(), erros.iter().take(std::env::var("P8_LISTAR").ok().and_then(|v| v.parse().ok()).unwrap_or(60)).cloned().collect::<Vec<_>>().join("\n"));
}
