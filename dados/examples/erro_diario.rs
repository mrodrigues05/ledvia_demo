//! Mede o erro da projeção do mês (`motor::diario`) em todos os clientes de um banco.
//! Só lê o banco. Uso: cargo run -p dados --example erro_diario -- <banco.db> <último mês completo, AAAA-MM>

use std::collections::BTreeMap;

use dados::diario::{MESES_ANTERIORES, medir_erro, meses};
use dados::util::somar_meses;

fn mediana(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 { f64::NAN } else { (v[(n - 1) / 2] + v[n / 2]) / 2.0 }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let [_, banco, ultimo] = args.as_slice() else { anyhow::bail!("uso: erro_diario <banco.db> <AAAA-MM>") };
    let pool = sqlx::SqlitePool::connect(&format!("sqlite://{banco}?mode=ro")).await?;
    let competencias: Vec<String> = (0..MESES_ANTERIORES as i32).rev().filter_map(|k| somar_meses(ultimo, -k)).collect();
    let clientes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes ORDER BY id").fetch_all(&pool).await?;
    let mut geral: BTreeMap<u32, Vec<(f64, f64)>> = BTreeMap::new();
    println!("Mediana do tamanho do erro em R$ (e em % da receita do mês), por dia do corte");
    for (id, nome) in clientes {
        let ms = meses(&pool, id, &competencias).await?;
        print!("{nome:42}");
        for dia in [10, 15, 20] {
            let erros: Vec<(f64, f64)> = medir_erro(&ms, dia)
                .iter()
                .map(|t| {
                    let receita: i64 = ms.iter().filter(|m| m.competencia == t.competencia).flat_map(|m| &m.movimentos).filter(|m| m.receita).map(|m| m.centavos).sum();
                    (t.erro.abs() as f64 / 100.0, t.erro.abs() as f64 / receita as f64 * 100.0)
                })
                .collect();
            print!("  dia {dia}: {:9.0} ({:4.1}%) n={}", mediana(erros.iter().map(|e| e.0).collect()), mediana(erros.iter().map(|e| e.1).collect()), erros.len());
            geral.entry(dia).or_default().extend(erros);
        }
        println!();
    }
    for (dia, e) in geral {
        println!("Todos, dia {dia}: R$ {:.0} ({:.1}% da receita), {} testes", mediana(e.iter().map(|x| x.0).collect()), mediana(e.iter().map(|x| x.1).collect()), e.len());
    }
    Ok(())
}
