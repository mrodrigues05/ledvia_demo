//! Notas fiscais × receita lançada, mês a mês: lê as notas que valem e os lançamentos de receita
//! bruta e entrega a comparação ao motor (`motor::fiscal`). Aqui só tem consulta.

use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use motor::avisos::SemPar;
use motor::fiscal::{Comparacao, DIAS_JANELA, NotaVenda, ReceitaLancada, comparar};
use serde::Serialize;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::util::de_json_em_lote;

/// Quantos itens de cada lista vão para a tela (os totais contam todos).
const MAX_LISTA: usize = 100;

#[derive(Debug, Clone, Serialize)]
pub struct Mes {
    pub competencia: String,
    pub notas: i64,
    pub notas_centavos: i64,
    pub receita_centavos: i64,
    pub diferenca_centavos: i64,
}

/// Notas que chegaram e não entram na conta, por motivo.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Fora {
    /// cancelada | substituida | homologacao | nao_autorizada | de_terceiros | sem_valor
    pub situacao: String,
    pub qtd: i64,
    pub centavos: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotasDoMes {
    pub competencia: String,
    /// Os 12 meses até `competencia` que têm nota.
    pub meses: Vec<Mes>,
    pub resumo: Comparacao,
    pub fora: Vec<Fora>,
    /// Compras do mês pelas notas de entrada.
    pub compras_centavos: i64,
    /// Dados das notas e dos lançamentos citados no resumo, por id.
    pub notas: HashMap<i64, NotaVenda>,
    pub lancamentos: HashMap<i64, ReceitaLancada>,
}

impl NotasDoMes {
    /// Só o que a IA precisa para explicar: os totais, a conta e as dez maiores de cada lista.
    pub fn para_ia(&self) -> NotasDoMes {
        let mut d = self.clone();
        let r = &mut d.resumo;
        r.sem_lancamento.truncate(10);
        r.sem_nota.truncate(10);
        r.valor_diferente.truncate(10);
        r.canceladas_lancadas.truncate(10);
        let ligadas: Vec<_> = r.valor_diferente.iter().chain(&r.canceladas_lancadas).collect();
        d.notas.retain(|id, _| r.sem_lancamento.contains(id) || ligadas.iter().any(|l| l.notas.contains(id)));
        d.lancamentos.retain(|id, _| r.sem_nota.contains(id) || ligadas.iter().any(|l| l.lancamentos.contains(id)));
        d
    }
}

type LinhaNota = (i64, Option<String>, Option<String>, String, i64, Option<String>, Option<String>);

fn nota(l: LinhaNota) -> Option<NotaVenda> {
    let (id, numero, modelo, data, centavos, documento, nome) = l;
    Some(NotaVenda { id, numero, modelo, data: dia(&data)?, centavos, documento, nome })
}

fn dia(t: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(t.get(..10)?, "%Y-%m-%d").ok()
}

async fn vendas(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Vec<NotaVenda>, sqlx::Error> {
    let lote: Option<String> = sqlx::query_scalar(
        "SELECT json_group_array(json_array(id, numero, modelo, data_emissao, venda_centavos, documento, nome)) FROM (
         SELECT n.id, n.numero, n.modelo, n.data_emissao, n.venda_centavos, p.documento, p.nome
         FROM vw_notas_validas n LEFT JOIN contrapartes p ON p.id = n.contraparte_id
         WHERE n.cliente_id = ? AND n.data_emissao >= ? AND n.data_emissao <= ? AND n.venda_centavos <> 0 ORDER BY n.data_emissao, n.id)",
    )
    .bind(cliente_id)
    .bind(de)
    .bind(ate)
    .fetch_one(pool)
    .await?;
    Ok(de_json_em_lote::<LinhaNota>(lote)?.into_iter().filter_map(nota).collect())
}

async fn canceladas(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Vec<NotaVenda>, sqlx::Error> {
    let l: Vec<LinhaNota> = sqlx::query_as(
        "SELECT n.id, n.numero, n.modelo, n.data_emissao, COALESCE(n.venda_centavos, CAST(ROUND(n.valor_total * 100) AS INTEGER)), p.documento, p.nome
         FROM notas_fiscais n LEFT JOIN contrapartes p ON p.id = n.contraparte_id
         WHERE n.cliente_id = ? AND n.data_emissao >= ? AND n.data_emissao <= ? AND n.tipo = 'saida' AND n.situacao IN ('cancelada', 'substituida')
         ORDER BY n.data_emissao, n.id",
    )
    .bind(cliente_id)
    .bind(de)
    .bind(ate)
    .fetch_all(pool)
    .await?;
    // a mesma nota vinda de duas fontes conta uma vez
    let mut vistas = std::collections::HashSet::new();
    Ok(l.into_iter().filter_map(nota).filter(|n| n.numero.is_none() || vistas.insert((n.numero.clone(), n.data, n.centavos))).collect())
}

async fn receitas(pool: &SqlitePool, cliente_id: i64, de: &str, ate: &str) -> Result<Vec<ReceitaLancada>, sqlx::Error> {
    type Linha = (i64, String, i64, Option<String>, Option<String>, Option<String>, Option<String>);
    let lote: Option<String> = sqlx::query_scalar(
        "SELECT json_group_array(json_array(id, dia, centavos, documento, descricao, parte_documento, parte)) FROM (
         SELECT l.id, l.data_competencia AS dia, CAST(ROUND(l.valor * 100) AS INTEGER) AS centavos, l.documento, l.descricao, p.documento AS parte_documento, p.nome AS parte
         FROM lancamentos l JOIN categorias c ON c.id = l.categoria_id LEFT JOIN contrapartes p ON p.id = l.contraparte_id
         WHERE l.cliente_id = ? AND l.data_competencia >= ? AND l.data_competencia <= ? AND l.tipo = 'receita' AND l.status <> 'cancelado'
           AND c.grupo_dre = 'receita_bruta' ORDER BY l.data_competencia, l.id)",
    )
    .bind(cliente_id)
    .bind(de)
    .bind(ate)
    .fetch_one(pool)
    .await?;
    Ok(de_json_em_lote::<Linha>(lote)?
        .into_iter()
        .filter_map(|(id, data, centavos, documento, descricao, contraparte_documento, contraparte)| {
            Some(ReceitaLancada { id, data: dia(&data)?, centavos, documento, descricao, contraparte_documento, contraparte })
        })
        .collect())
}

fn limites(competencia: &str) -> Option<(NaiveDate, NaiveDate)> {
    let de = NaiveDate::parse_from_str(&format!("{competencia}-01"), "%Y-%m-%d").ok()?;
    let ate = de.checked_add_months(chrono::Months::new(1))? - Duration::days(1);
    Some((de, ate))
}

/// Comparação de um período, com as notas citadas.
pub struct Periodo {
    pub resumo: Comparacao,
    pub notas: HashMap<i64, NotaVenda>,
}

/// Os três meses até `ate_comp`; `None` se não há nota de venda ou receita para comparar.
pub async fn trimestre(pool: &SqlitePool, cliente_id: i64, ate_comp: &str) -> Result<Option<Periodo>, sqlx::Error> {
    let tem: Option<i64> = sqlx::query_scalar("SELECT 1 FROM notas_fiscais WHERE cliente_id = ? LIMIT 1").bind(cliente_id).fetch_optional(pool).await?;
    let (Some(_), Some((_, ate)), Some((de, _))) = (tem, limites(ate_comp), crate::util::somar_meses(ate_comp, -2).as_deref().and_then(limites)) else {
        return Ok(None);
    };
    let (resumo, n, c, _) = carregar(pool, cliente_id, de, ate).await?;
    if resumo.notas == 0 || resumo.receita_centavos == 0 {
        return Ok(None);
    }
    Ok(Some(Periodo { resumo, notas: n.into_iter().chain(c).map(|x| (x.id, x)).collect() }))
}

/// Só a comparação do mês; `None` se a empresa não tem nota de venda nele.
pub async fn comparar_mes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<Comparacao>, sqlx::Error> {
    let Some((de, ate)) = limites(competencia) else { return Ok(None) };
    let tem: Option<i64> = sqlx::query_scalar("SELECT 1 FROM notas_fiscais WHERE cliente_id = ? AND data_emissao >= ? AND data_emissao <= ? LIMIT 1")
        .bind(cliente_id)
        .bind(de.to_string())
        .bind(ate.to_string())
        .fetch_optional(pool)
        .await?;
    if tem.is_none() {
        return Ok(None);
    }
    let resumo = carregar(pool, cliente_id, de, ate).await?.0;
    Ok((resumo.notas > 0).then_some(resumo))
}

type Carga = (Comparacao, Vec<NotaVenda>, Vec<NotaVenda>, Vec<ReceitaLancada>);

async fn carregar(pool: &SqlitePool, cliente_id: i64, de: NaiveDate, ate: NaiveDate) -> Result<Carga, sqlx::Error> {
    let (a, b) = ((de - Duration::days(DIAS_JANELA)).to_string(), (ate + Duration::days(DIAS_JANELA)).to_string());
    let (n, c, r) = tokio::try_join!(vendas(pool, cliente_id, &a, &b), canceladas(pool, cliente_id, &a, &b), receitas(pool, cliente_id, &a, &b))?;
    // comparar milhares de notas é conta pesada: fora do laço do servidor
    tokio::task::spawn_blocking(move || (comparar(&n, &c, &r, de, ate), n, c, r)).await.map_err(|e| sqlx::Error::Io(std::io::Error::other(e)))
}

/// A tela do mês. `None` = competência inválida.
pub async fn do_mes(pool: &SqlitePool, cliente_id: i64, competencia: &str) -> Result<Option<NotasDoMes>, sqlx::Error> {
    let Some((de, ate)) = limites(competencia) else { return Ok(None) };
    let (mut resumo, n, c, r) = carregar(pool, cliente_id, de, ate).await?;
    let ini12 = crate::util::somar_meses(competencia, -11).unwrap_or_else(|| competencia.to_string());
    let mut meses: Vec<(String, i64, i64)> = Vec::new();
    let (por_mes, receita_mes, fora, compras) = tokio::try_join!(
        sqlx::query_as::<_, (String, i64, i64)>(
            "SELECT substr(data_emissao, 1, 7), COUNT(*), SUM(venda_centavos) FROM vw_notas_validas
             WHERE cliente_id = ? AND data_emissao >= ? AND data_emissao <= ? AND venda_centavos > 0 GROUP BY 1 ORDER BY 1",
        )
        .bind(cliente_id)
        .bind(format!("{ini12}-01"))
        .bind(ate.to_string())
        .fetch_all(pool),
        sqlx::query_as::<_, (String, i64)>(
            "SELECT a.competencia, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
             WHERE a.cliente_id = ? AND a.competencia >= ? AND a.competencia <= ? AND a.qtd > 0 AND a.tipo = 'receita' AND c.grupo_dre = 'receita_bruta' GROUP BY 1",
        )
        .bind(cliente_id)
        .bind(&ini12)
        .bind(competencia)
        .fetch_all(pool),
        sqlx::query_as::<_, Fora>(
            "SELECT situacao, COUNT(*) AS qtd, SUM(COALESCE(venda_centavos, CAST(ROUND(valor_total * 100) AS INTEGER))) AS centavos FROM notas_fiscais
             WHERE cliente_id = ? AND data_emissao >= ? AND data_emissao <= ? AND situacao <> 'autorizada' GROUP BY 1 ORDER BY 2 DESC",
        )
        .bind(cliente_id)
        .bind(de.to_string())
        .bind(ate.to_string())
        .fetch_all(pool),
        sqlx::query_scalar::<_, i64>("SELECT COALESCE(SUM(compra_centavos), 0) FROM vw_notas_validas WHERE cliente_id = ? AND data_emissao >= ? AND data_emissao <= ?")
            .bind(cliente_id)
            .bind(de.to_string())
            .bind(ate.to_string())
            .fetch_one(pool),
    )?;
    meses.extend(por_mes);
    let receita_mes: HashMap<String, i64> = receita_mes.into_iter().collect();
    let meses = meses
        .into_iter()
        .map(|(competencia, notas, notas_centavos)| {
            let receita_centavos = receita_mes.get(&competencia).copied().unwrap_or(0);
            Mes { competencia, notas, notas_centavos, receita_centavos, diferenca_centavos: notas_centavos - receita_centavos }
        })
        .collect();

    resumo.sem_lancamento.truncate(MAX_LISTA);
    resumo.sem_nota.truncate(MAX_LISTA);
    resumo.valor_diferente.truncate(MAX_LISTA);
    resumo.canceladas_lancadas.truncate(MAX_LISTA);
    let ligadas = || resumo.valor_diferente.iter().chain(&resumo.canceladas_lancadas);
    let ids_n: std::collections::HashSet<i64> = resumo.sem_lancamento.iter().chain(ligadas().flat_map(|l| &l.notas)).copied().collect();
    let ids_r: std::collections::HashSet<i64> = resumo.sem_nota.iter().chain(ligadas().flat_map(|l| &l.lancamentos)).copied().collect();
    Ok(Some(NotasDoMes {
        competencia: competencia.to_string(),
        meses,
        fora,
        compras_centavos: compras,
        notas: n.into_iter().chain(c).filter(|x| ids_n.contains(&x.id)).map(|x| (x.id, x)).collect(),
        lancamentos: r.into_iter().filter(|x| ids_r.contains(&x.id)).map(|x| (x.id, x)).collect(),
        resumo,
    }))
}

/// Vendas e notas do mês em curso, para os avisos.
pub struct EmCurso {
    /// Os três meses anteriores: o cliente costuma ter as duas pontas?
    pub costume: Comparacao,
    /// Do dia 1 até `ate`, da maior para a menor.
    pub vendas_sem_nota: Vec<SemPar>,
    pub notas_sem_venda: Vec<SemPar>,
    pub ate: NaiveDate,
}

/// Compara o mês em curso até onde as **duas** pontas já chegaram, menos os dias que uma leva para
/// alcançar a outra ([`motor::fiscal::DIAS_NOTA_RECEITA`]). `Err` = por que não dá para comparar.
pub async fn em_curso(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: NaiveDate) -> Result<Result<EmCurso, String>, sqlx::Error> {
    let datas = crate::util::somar_meses(competencia, -3).as_deref().and_then(limites).zip(limites(competencia));
    let Some(((antes, _), (de, _))) = datas else { return Ok(Err("competência inválida".into())) };
    let ultima_nota = |a: NaiveDate, b: NaiveDate| {
        sqlx::query_scalar::<_, Option<String>>("SELECT MAX(data_emissao) FROM notas_fiscais WHERE cliente_id = ? AND data_emissao >= ? AND data_emissao < ? AND tipo = 'saida' AND situacao = 'autorizada'")
            .bind(cliente_id)
            .bind(a.to_string())
            .bind((b + Duration::days(1)).to_string())
            .fetch_one(pool)
    };
    if ultima_nota(antes, de - Duration::days(1)).await?.is_none() {
        return Ok(Err("Vendas e notas: não há nota de venda nos três meses anteriores para comparar.".into()));
    }
    let ultima_venda: Option<String> = sqlx::query_scalar(
        "SELECT MAX(data_competencia) FROM lancamentos WHERE cliente_id = ? AND data_competencia >= ? AND data_competencia < ? AND tipo = 'receita' AND status <> 'cancelado'",
    )
    .bind(cliente_id)
    .bind(de.to_string())
    .bind((hoje + Duration::days(1)).to_string())
    .fetch_one(pool)
    .await?;
    let (Some(n), Some(v)) = (ultima_nota(de, hoje).await?.as_deref().and_then(dia), ultima_venda.as_deref().and_then(dia)) else {
        return Ok(Err("Vendas e notas: o mês ainda não tem as duas pontas, notas e vendas.".into()));
    };
    let ate = n.min(v) - Duration::days(motor::fiscal::DIAS_NOTA_RECEITA);
    if ate < de {
        return Ok(Err("Vendas e notas: ainda é cedo no mês para comparar.".into()));
    }
    let (a, b) = ((antes - Duration::days(DIAS_JANELA)).to_string(), (hoje + Duration::days(DIAS_JANELA)).to_string());
    let (notas, canc, rec) = tokio::try_join!(vendas(pool, cliente_id, &a, &b), canceladas(pool, cliente_id, &a, &b), receitas(pool, cliente_id, &a, &b))?;
    tokio::task::spawn_blocking(move || {
        let costume = comparar(&notas, &canc, &rec, antes, de - Duration::days(1));
        let atual = comparar(&notas, &canc, &rec, de, ate);
        let linha = |oque: String, data: NaiveDate, centavos: i64, quem: Option<&str>| SemPar {
            centavos,
            linha: format!("{oque} de {}{}: {}", data.format("%d/%m"), quem.map(|q| format!(", {q}")).unwrap_or_default(), motor::simples::brl(centavos as f64 / 100.0)),
        };
        let por_id: HashMap<i64, &ReceitaLancada> = rec.iter().map(|r| (r.id, r)).collect();
        let vendas_sem_nota = atual
            .sem_nota
            .iter()
            .filter_map(|id| por_id.get(id))
            .map(|r| linha(r.descricao.clone().unwrap_or_else(|| "Venda".into()), r.data, r.centavos, r.contraparte.as_deref()))
            .collect();
        let por_id: HashMap<i64, &NotaVenda> = notas.iter().map(|n| (n.id, n)).collect();
        let notas_sem_venda = atual
            .sem_lancamento
            .iter()
            .filter_map(|id| por_id.get(id))
            .map(|n| linha(format!("Nota {}", n.numero.as_deref().unwrap_or("sem número")), n.data, n.centavos, n.nome.as_deref()))
            .collect();
        Ok(EmCurso { costume, vendas_sem_nota, notas_sem_venda, ate })
    })
    .await
    .map_err(|e| sqlx::Error::Io(std::io::Error::other(e)))
}

/// Avisos do envio sobre notas que não entram na conta (cancelada, de outra empresa, de teste).
pub async fn avisos_do_envio(pool: &SqlitePool, fonte_id: i64, brutos: &[i64]) -> Result<Vec<String>, sqlx::Error> {
    let mut por: HashMap<String, i64> = HashMap::new();
    for parte in brutos.chunks(500) {
        let mut q = QueryBuilder::<Sqlite>::new("SELECT situacao, COUNT(*) FROM notas_fiscais WHERE fonte_id = ");
        q.push_bind(fonte_id).push(" AND situacao <> 'autorizada' AND bruto_id IN (");
        let mut s = q.separated(", ");
        parte.iter().for_each(|b| {
            s.push_bind(*b);
        });
        q.push(") GROUP BY 1");
        for (sit, n) in q.build_query_as::<(String, i64)>().fetch_all(pool).await? {
            *por.entry(sit).or_default() += n;
        }
    }
    let frase = |s: &str, n: i64| -> Option<String> {
        let (um, varias) = match s {
            "cancelada" => ("nota cancelada fica fora da conta", "notas canceladas ficam fora da conta"),
            "substituida" => ("nota substituída por outra fica fora da conta", "notas substituídas por outras ficam fora da conta"),
            "homologacao" => ("nota de teste (homologação) fica fora da conta", "notas de teste (homologação) ficam fora da conta"),
            "nao_autorizada" => ("nota não autorizada pela Sefaz fica fora da conta", "notas não autorizadas pela Sefaz ficam fora da conta"),
            "de_terceiros" => ("nota é de outra empresa: o CNPJ deste cliente não aparece nela", "notas são de outras empresas: o CNPJ deste cliente não aparece nelas"),
            "sem_valor" => ("nota sem valor fica fora da conta", "notas sem valor ficam fora da conta"),
            _ => return None,
        };
        Some(crate::util::qtd(n, um, varias))
    };
    let mut v: Vec<(i64, String)> = por.into_iter().filter_map(|(s, n)| Some((n, frase(&s, n)?))).collect();
    v.sort_by(|a, b| b.cmp(a));
    Ok(v.into_iter().map(|(_, f)| f).collect())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::cofre::Cofre;
    use crate::fontes::Entrada;
    use crate::pipeline::{criar_cliente, fonte_de_arquivo, ingerir};

    const A: &str = "90000001000138";
    const B: &str = "90000002000182";

    fn chave(n: u32) -> String {
        format!("352611{A}55001{n:09}1000000010")
    }
    fn nfe(n: u32, dia: u32, valor: &str) -> String {
        let ch = chave(n);
        format!(
            "<nfeProc><NFe><infNFe Id=\"NFe{ch}\"><ide><mod>55</mod><nNF>{n}</nNF><dhEmi>2026-11-{dia:02}T10:00:00-03:00</dhEmi><tpNF>1</tpNF></ide>\
             <emit><CNPJ>{A}</CNPJ><xNome>A</xNome></emit><dest><CNPJ>{B}</CNPJ><xNome>Mercado Fictício</xNome></dest>\
             <det><prod><NCM>19059090</NCM><CFOP>5102</CFOP><vProd>{valor}</vProd></prod></det>\
             <total><ICMSTot><vProd>{valor}</vProd><vNF>{valor}</vNF></ICMSTot></total></infNFe></NFe>\
             <protNFe><infProt><chNFe>{ch}</chNFe><cStat>100</cStat></infProt></protNFe></nfeProc>"
        )
    }
    fn cancela(n: u32) -> String {
        format!("<procEventoNFe><evento><infEvento><chNFe>{}</chNFe><tpEvento>110111</tpEvento></infEvento></evento></procEventoNFe>", chave(n))
    }
    fn xmls(v: &[String]) -> Entrada {
        Entrada::Arquivos { arquivos: v.iter().enumerate().map(|(i, x)| (format!("{i}.xml"), x.as_bytes().to_vec())).collect() }
    }

    #[tokio::test]
    async fn notas_contra_receita_com_cancelamento_em_qualquer_ordem() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = Cofre::com_chave(&[1; 32]);
        let cli = criar_cliente(&pool, "A", Some(A), None, None).await.unwrap().id;
        let plan = fonte_de_arquivo(&pool, &cofre, cli, "planilha", "P").await.unwrap().id;
        let xml = fonte_de_arquivo(&pool, &cofre, cli, "nfe_xml", "X").await.unwrap().id;
        let csv = "Data de competência;Descrição;Valor;Tipo;Categoria;Cliente/Fornecedor;Situação;Documento\n\
                   03/11/2026;Venda;100,00;Receita;Vendas de mercadorias;Mercado Fictício;Pago;NF 1\n\
                   05/11/2026;Venda;200,00;Receita;Vendas de mercadorias;Mercado Fictício;Pago;NF 2\n\
                   09/11/2026;Venda balcão;77,00;Receita;Vendas de mercadorias;;Pago;\n";
        assert_eq!(ingerir(&pool, &cofre, plan, Entrada::Arquivo { nome: "l.csv".into(), bytes: csv.as_bytes().to_vec() }).await.unwrap().status, "sucesso");
        // o cancelamento da 2 chega antes dela
        let i = ingerir(&pool, &cofre, xml, xmls(&[cancela(2)])).await.unwrap();
        assert_eq!(i.status, "sucesso", "{:?}", i.erro);
        let i = ingerir(&pool, &cofre, xml, xmls(&[nfe(1, 3, "100.00"), nfe(2, 5, "200.00"), nfe(3, 7, "300.00")])).await.unwrap();
        assert!(i.avisos.iter().any(|a| a == "1 nota cancelada fica fora da conta"), "{:?}", i.avisos);

        let m = do_mes(&pool, cli, "2026-11").await.unwrap().unwrap();
        let r = &m.resumo;
        assert_eq!((r.notas, r.notas_centavos, r.receita_centavos, r.diferenca_centavos), (2, 40_000, 37_700, 2_300));
        assert_eq!((r.sem_lancamento_centavos, r.sem_nota_centavos, r.canceladas_lancadas_centavos), (30_000, 7_700, 20_000));
        assert_eq!(m.notas[&r.sem_lancamento[0]].numero.as_deref(), Some("3"));
        assert_eq!((m.fora.len(), m.fora[0].situacao.as_str(), m.meses.len()), (1, "cancelada", 1));
        // o fechamento usa o mesmo número
        let f = crate::metricas::fechamento(&pool, cli, "2026-11").await.unwrap().notas_vs_receita;
        assert_eq!((f.notas_saida, f.receita_lancada, f.diferenca), (400.0, 377.0, 23.0));
        // a conferência aponta os dois casos com o valor
        let ach = crate::conferencia::rodar(&pool, cli).await.unwrap();
        let v = |regra: &str| ach.iter().find(|a| a.regra == regra).map(|a| a.centavos);
        assert_eq!((v("nota_sem_receita"), v("receita_de_nota_cancelada")), (Some(30_000), Some(20_000)));

        // o cancelamento da 3 chega depois; reenviar as notas não a ressuscita
        ingerir(&pool, &cofre, xml, xmls(&[cancela(3)])).await.unwrap();
        ingerir(&pool, &cofre, xml, xmls(&[nfe(3, 7, "300.00")])).await.unwrap();
        crate::pipeline::reprocessar(&pool, xml).await.unwrap();
        let r = do_mes(&pool, cli, "2026-11").await.unwrap().unwrap().resumo;
        assert_eq!((r.notas, r.sem_lancamento_centavos), (1, 0));

        // a mesma nota vinda da API do ERP não conta duas vezes
        sqlx::query("INSERT INTO fontes (cliente_id, tipo, nome) VALUES (?, 'bling', 'Bling')").bind(cli).execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO notas_fiscais (cliente_id, chave, numero, tipo, data_emissao, valor_total, situacao, fonte_id, id_externo)
             SELECT ?1, ?2, '1', 'saida', '2026-11-03', 100, 'autorizada', id, 'nfe:77' FROM fontes WHERE tipo = 'bling'",
        )
        .bind(cli)
        .bind(chave(1))
        .execute(&pool)
        .await
        .unwrap();
        let r = do_mes(&pool, cli, "2026-11").await.unwrap().unwrap().resumo;
        assert_eq!((r.notas, r.notas_centavos), (1, 10_000));
        assert!(do_mes(&pool, cli, "2026-13").await.unwrap().is_none());
        // cliente sem nota nenhuma: nada a comparar
        let outro = criar_cliente(&pool, "B", None, None, None).await.unwrap().id;
        assert!(trimestre(&pool, outro, "2026-11").await.unwrap().is_none());
        assert_eq!(do_mes(&pool, outro, "2026-11").await.unwrap().unwrap().resumo, Comparacao::default());
    }
}
