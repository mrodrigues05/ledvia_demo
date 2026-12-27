//! Mede os avisos do mês em curso nos dados fictícios da demo (16 empresas): quantos aparecem, quantos são
//! falsos e, tirando uma conta de cada vez, quantas o motor percebe.
//! Uso: cargo run -p dados --example medir_avisos -- <pasta temporária>
//!
//! Para cada mês de junho a dezembro e cada dia de leitura, o banco é cortado naquele dia (nada do futuro
//! fica visível) e os avisos são calculados como na tela. Na demo toda conta mensal vem todo mês: qualquer
//! "conta que faltou" é falsa. Para medir acertos, cada conta mensal já vencida é apagada e a conta refeita.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use dados::avisos_mes::{MESES_HISTORICO, contas_que_faltaram, do_cliente, repetidas};
use dados::util::competencia_de;

const DIAS: [u32; 4] = [10, 15, 20, 28];

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let pasta = std::env::args().nth(1).ok_or_else(|| anyhow::anyhow!("uso: medir_avisos <pasta temporária>"))?;
    let base = format!("{pasta}/base.db");
    {
        let pool = dados::conectar(&format!("sqlite://{base}")).await?;
        dados::demo::carregar_demo_ampliada(&pool, &dados::cofre::Cofre::com_chave(&[3; 32])).await?;
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&pool).await?;
        pool.close().await;
    }
    let mut por_tipo: BTreeMap<(&str, u32), usize> = BTreeMap::new();
    let (mut leituras, mut acertos, mut perdidas, mut cedo) = (0, 0, BTreeMap::<String, usize>::new(), 0);
    for mes in 6..=12u32 {
        for d in DIAS {
            let hoje = NaiveDate::from_ymd_opt(2026, mes, d).unwrap();
            if hoje > dados::demo::data_corte() {
                continue;
            }
            let copia = format!("{pasta}/corte.db");
            for f in ["corte.db", "corte.db-wal", "corte.db-shm"] {
                let _ = std::fs::remove_file(format!("{pasta}/{f}"));
            }
            std::fs::copy(&base, &copia)?;
            let pool = dados::conectar(&format!("sqlite://{copia}")).await?;
            for sql in ["DELETE FROM movimentos_bancarios WHERE data > ?", "DELETE FROM lancamentos WHERE data_competencia > ?", "DELETE FROM notas_fiscais WHERE data_emissao > ?"] {
                sqlx::query(sqlx::AssertSqlSafe(sql)).bind(format!("{hoje}T99")).execute(&pool).await?;
            }
            let clientes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes ORDER BY id").fetch_all(&pool).await?;
            for (id, nome) in clientes {
                leituras += 1;
                let r = do_cliente(&pool, id, hoje).await?;
                for a in &r.avisos {
                    *por_tipo.entry((a.tipo, mes)).or_default() += 1;
                    if d == 28 || mes == 12 && d == 15 || a.tipo.ends_with("faltou") {
                        println!("{hoje} {nome}: {} | {}", a.titulo, dados::util::formatar_reais(a.centavos as f64 / 100.0));
                    }
                }
                // uma conta mensal por vez: a que vem uma vez em cada um dos meses anteriores e já veio neste
                let e = repetidas(&pool, id, &competencia_de(hoje), hoje).await?;
                let mut contas: BTreeMap<(String, String), Vec<NaiveDate>> = BTreeMap::new();
                for l in e.lancados.iter().filter(|l| !l.receita) {
                    if let (Some(c), Some(p)) = (&l.conta, &l.contraparte) {
                        contas.entry((c.clone(), p.clone())).or_default().push(l.data);
                    }
                }
                let meses = e.meses_com_dado.len().min(MESES_HISTORICO as usize) + 1;
                for ((c, p), datas) in contas {
                    let distintos: std::collections::BTreeSet<String> = datas.iter().map(|x| competencia_de(*x)).collect();
                    let Some(neste) = datas.iter().filter(|x| competencia_de(**x) == e.competencia).max() else { continue };
                    // conta mensal na demo = o mesmo dia todo mês; compra em dia sorteado não tem "a do mês"
                    if distintos.len() != meses || datas.len() != meses || datas.iter().any(|x| x.day() != neste.day()) {
                        continue;
                    }
                    let mut sem = e.clone();
                    sem.lancados.retain(|l| !(l.conta.as_deref() == Some(&c) && l.contraparte.as_deref() == Some(&p) && competencia_de(l.data) == e.competencia));
                    let (avisos, _) = contas_que_faltaram(&sem);
                    if avisos.iter().any(|a| a.titulo.contains(&c)) {
                        acertos += 1;
                    } else if d < neste.day() + dados::avisos_mes::FOLGA_DIAS {
                        cedo += 1;
                    } else {
                        *perdidas.entry(format!("{c} (dia {}, lido dia {d})", neste.day())).or_default() += 1;
                    }
                }
            }
            pool.close().await;
        }
    }
    println!("\n{leituras} leituras (empresa × dia). Avisos por tipo e mês:");
    for ((t, m), n) in por_tipo {
        println!("  {t} {m:02}/2026: {n}");
    }
    println!("Contas mensais apagadas uma a uma: {acertos} percebidas, {cedo} ainda dentro da folga, {} perdidas: {perdidas:?}", perdidas.values().sum::<usize>());
    Ok(())
}
