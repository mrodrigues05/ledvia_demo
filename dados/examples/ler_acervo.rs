//! Passa o acervo de XML pelo leitor do app, para comparar com o da calculadora:
//!   cargo run --release -p dados --example ler_acervo -- <acervo> <saida.json>
//! Ver scripts/site/acervo-xml/LEIA-ME.md.
use dados::fontes::notas_xml::ler_xml;
use motor::fiscal::operacao;
use serde_json::json;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (acervo, saida) = (args.next().expect("acervo"), args.next().expect("saida"));
    let man: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(format!("{acervo}/manifesto.json"))?)?;
    let mut res = serde_json::Map::new();
    let mut tempo = std::time::Duration::ZERO;
    for m in &man {
        let nome = m["arquivo"].as_str().unwrap_or_default();
        let texto = dados::util::decodificar_texto(&std::fs::read(format!("{acervo}/{nome}"))?);
        let t = std::time::Instant::now();
        let l = ler_xml(&texto);
        tempo += t.elapsed();
        let notas: Vec<_> = l.notas.iter().map(|n| json!({
            "tipo": n.modelo, "chave": n.id, "data": n.data, "cStat": n.c_stat, "homologacao": n.homologacao,
            "cancelada": n.cancelada, "substituida": n.substituida, "confere": n.confere, "leiaute": n.leiaute,
            "emit": n.emit, "dest": n.dest, "valor": n.total,
            "itens": n.itens.iter().map(|i| json!([i.cfop, operacao(&i.cfop).0, i.centavos, i.ncm, i.icms, i.pis])).collect::<Vec<_>>(),
        })).collect();
        res.insert(nome.into(), json!({"notas": notas, "canceladas": l.canceladas.iter().map(|c| &c.0).collect::<Vec<_>>(), "nao_conta": l.nao_conta, "desconhecido": l.desconhecido, "erro": l.erro}));
    }
    std::fs::write(saida, serde_json::to_vec(&res)?)?;
    println!("{} arquivos em {:.1} ms de leitura", man.len(), tempo.as_secs_f64() * 1e3);
    Ok(())
}
