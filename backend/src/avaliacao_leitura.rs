//! Avaliação da LEITURA de planilhas contra um gabarito.
//!
//! O conjunto fica em `avaliacao/planilhas` (gerado por
//! `scripts/avaliacao/gerar_planilhas.py`; sintético, com gabarito vindo do
//! gerador). Para cada arquivo, compara o que o leitor montou com o esperado:
//! empresas encontradas, número de lançamentos, receita e despesa ao centavo
//! (no total e mês a mês) e o grupo da DRE das contas sem ambiguidade.
//!
//! Dois modos: `regras` (determinístico, roda no `cargo test` contra a linha
//! de base) e `ia` (mapeamento e classificação pelo modelo, com as mesmas
//! travas da importação; custa tokens, roda pelo binário `avaliar_leitura`).

use std::collections::{BTreeMap, HashMap};

use dados::util::normalizar_texto;
use motor::planilha::{self, Classe, Montagem};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::ia::Ia;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Totais {
    pub receita: i64,
    pub despesa: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmpresaEsperada {
    pub nome: String,
    pub lancamentos: usize,
    pub receita: i64,
    pub despesa: i64,
    pub meses: BTreeMap<String, Totais>,
    #[serde(default)]
    pub grupos: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Gabarito {
    pub arquivo: String,
    pub descricao: String,
    pub dificuldade: String,
    pub empresas: Vec<EmpresaEsperada>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Nota {
    pub arquivo: String,
    pub dificuldade: String,
    pub empresas_esperadas: usize,
    pub empresas_encontradas: usize,
    /// Empresas montadas que não estão no gabarito (ex.: aba de resumo lida como empresa).
    pub empresas_a_mais: usize,
    pub lancamentos_certos: usize,
    pub totais_certos: usize,
    pub meses_certos: usize,
    pub meses: usize,
    pub grupos_certos: usize,
    pub grupos: usize,
    /// Tudo certo: todas as empresas, nenhuma a mais, contagem e totais exatos em todos os meses.
    pub correto: bool,
    pub problemas: Vec<String>,
    pub erro: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Resumo {
    pub modo: String,
    pub arquivos: usize,
    pub corretos: usize,
    pub meses_certos: usize,
    pub meses: usize,
    pub grupos_certos: usize,
    pub grupos: usize,
    pub por_dificuldade: BTreeMap<String, (usize, usize)>,
    pub notas: Vec<Nota>,
}

impl Resumo {
    pub fn de(modo: &str, notas: Vec<Nota>) -> Resumo {
        let mut r = Resumo { modo: modo.into(), arquivos: notas.len(), ..Default::default() };
        for n in &notas {
            r.corretos += n.correto as usize;
            r.meses_certos += n.meses_certos;
            r.meses += n.meses;
            r.grupos_certos += n.grupos_certos;
            r.grupos += n.grupos;
            let d = r.por_dificuldade.entry(n.dificuldade.clone()).or_default();
            d.0 += n.correto as usize;
            d.1 += 1;
        }
        r.notas = notas;
        r
    }

    pub fn texto(&self) -> String {
        let pct = |a: usize, b: usize| if b == 0 { 0.0 } else { 100.0 * a as f64 / b as f64 };
        let mut s = format!(
            "Leitura ({}): {}/{} arquivos corretos ({:.0}%) · meses {}/{} ({:.0}%) · grupos {}/{} ({:.0}%)\n",
            self.modo,
            self.corretos,
            self.arquivos,
            pct(self.corretos, self.arquivos),
            self.meses_certos,
            self.meses,
            pct(self.meses_certos, self.meses),
            self.grupos_certos,
            self.grupos,
            pct(self.grupos_certos, self.grupos)
        );
        for (d, (c, t)) in &self.por_dificuldade {
            s += &format!("  {d}: {c}/{t}\n");
        }
        for n in &self.notas {
            let marca = if n.correto { "ok " } else { "ERR" };
            s += &format!("  {marca} {} — meses {}/{}, grupos {}/{}", n.arquivo, n.meses_certos, n.meses, n.grupos_certos, n.grupos);
            if let Some(e) = &n.erro {
                s += &format!(" — erro: {e}");
            }
            for p in n.problemas.iter().take(3) {
                s += &format!("\n        {p}");
            }
            s += "\n";
        }
        s
    }
}

fn mesmo_nome(a: &str, b: &str) -> bool {
    let (a, b) = (normalizar_texto(a), normalizar_texto(b));
    !a.is_empty() && !b.is_empty() && (a == b || a.contains(&b) || b.contains(&a))
}

fn reais(c: i64) -> String {
    format!("{:.2}", c as f64 / 100.0)
}

/// Totais por mês (AAAA-MM) do que foi montado, sem cancelados.
fn totais_do_livro(m: &Montagem) -> (usize, BTreeMap<String, Totais>) {
    let mut meses: BTreeMap<String, Totais> = BTreeMap::new();
    let mut n = 0;
    for l in m.livro.lancamentos.iter().filter(|l| l.status != "cancelado") {
        n += 1;
        let t = meses.entry(l.data_competencia.chars().take(7).collect()).or_default();
        if l.tipo == "receita" {
            t.receita += l.centavos;
        } else {
            t.despesa += l.centavos;
        }
    }
    (n, meses)
}

/// Grupo da DRE que o livro deu à conta com esse rótulo (pela categoria ou pela descrição).
fn grupo_da_conta(m: &Montagem, rotulo: &str) -> Option<String> {
    let alvo = normalizar_texto(rotulo);
    let l = m.livro.lancamentos.iter().find(|l| {
        l.categoria.as_deref().is_some_and(|c| normalizar_texto(c) == alvo) || l.descricao.as_deref().is_some_and(|d| normalizar_texto(d) == alvo || normalizar_texto(d).starts_with(&format!("{alvo} ")))
    })?;
    let cat = l.categoria.clone()?;
    Some(m.livro.grupos.get(&cat).cloned().unwrap_or_else(|| motor::classificar::classificar(&cat, &l.tipo).to_string()))
}

pub fn pontuar(g: &Gabarito, montagens: &[Montagem]) -> Nota {
    let mut n = Nota { arquivo: g.arquivo.clone(), dificuldade: g.dificuldade.clone(), empresas_esperadas: g.empresas.len(), ..Default::default() };
    let mut usadas = vec![false; montagens.len()];
    let mut tudo = true;
    for e in &g.empresas {
        n.meses += e.meses.len();
        n.grupos += e.grupos.len();
        // pelo nome; com uma empresa esperada e uma montada, vale mesmo com outro nome
        let achou = montagens.iter().enumerate().position(|(i, m)| !usadas[i] && mesmo_nome(&m.empresa, &e.nome)).or_else(|| (g.empresas.len() == 1 && montagens.len() == 1).then_some(0));
        let Some(i) = achou else {
            n.problemas.push(format!("{}: empresa não encontrada (montadas: {})", e.nome, montagens.iter().map(|m| m.empresa.as_str()).collect::<Vec<_>>().join(", ")));
            tudo = false;
            continue;
        };
        usadas[i] = true;
        n.empresas_encontradas += 1;
        let m = &montagens[i];
        let (qtd, meses) = totais_do_livro(m);
        if qtd == e.lancamentos {
            n.lancamentos_certos += 1;
        } else {
            n.problemas.push(format!("{}: {qtd} lançamentos, esperado {}", e.nome, e.lancamentos));
            tudo = false;
        }
        let total = meses.values().fold(Totais::default(), |a, t| Totais { receita: a.receita + t.receita, despesa: a.despesa + t.despesa });
        if total.receita == e.receita && total.despesa == e.despesa {
            n.totais_certos += 1;
        } else {
            n.problemas.push(format!("{}: receita {} / despesa {}, esperado {} / {}", e.nome, reais(total.receita), reais(total.despesa), reais(e.receita), reais(e.despesa)));
            tudo = false;
        }
        for (mes, t) in &e.meses {
            if meses.get(mes) == Some(t) {
                n.meses_certos += 1;
            } else {
                tudo = false;
            }
        }
        if meses.keys().any(|k| !e.meses.contains_key(k)) {
            n.problemas.push(format!("{}: meses a mais {:?}", e.nome, meses.keys().filter(|k| !e.meses.contains_key(*k)).collect::<Vec<_>>()));
            tudo = false;
        }
        for (rotulo, esperado) in &e.grupos {
            match grupo_da_conta(m, rotulo) {
                Some(gr) if &gr == esperado => n.grupos_certos += 1,
                Some(gr) => n.problemas.push(format!("{}: '{rotulo}' em {gr}, esperado {esperado}", e.nome)),
                None => n.problemas.push(format!("{}: conta '{rotulo}' não encontrada", e.nome)),
            }
        }
    }
    n.empresas_a_mais = usadas.iter().filter(|u| !**u).count();
    if n.empresas_a_mais > 0 {
        n.problemas.push(format!("{} empresa(s) a mais: {}", n.empresas_a_mais, montagens.iter().zip(&usadas).filter(|(_, u)| !**u).map(|(m, _)| m.empresa.as_str()).collect::<Vec<_>>().join(", ")));
        tudo = false;
    }
    n.correto = tudo;
    n
}

/// Leitura só por regras (o que roda sem IA).
pub fn ler_por_regras(nome: &str, bytes: &[u8]) -> Result<Vec<Montagem>, String> {
    let arq = planilha::ler(nome, bytes)?;
    let m = planilha::sugerir(&arq);
    let l = planilha::aplicar(&arq, &m)?;
    Ok(planilha::montar(&l, &HashMap::new(), 1))
}

/// Leitura com a IA: mapeamento e classificação pelo modelo, aplicados pelo motor
/// (o mesmo caminho da importação, com as mesmas travas; sem memória do escritório).
pub async fn ler_com_ia(pool: &SqlitePool, ia: &Ia, nome: &str, bytes: &[u8]) -> Result<Vec<Montagem>, String> {
    let arq = planilha::ler(nome, bytes)?;
    let regras = planilha::sugerir(&arq);
    let amostra = planilha::amostra(&arq, 45);
    let prop = crate::ia::planilha::mapear(crate::ia::planilha::Uso { pool, cliente: None, escritorio: None, importacao: None }, ia, nome, &amostra, &regras).await?;
    let l = planilha::aplicar(&arq, &prop.mapeamento)?;
    let atividade = prop.empresas.iter().filter_map(|e| e.atividade.clone()).collect::<Vec<_>>().join(", ");
    let classes: HashMap<String, Classe> = crate::ia::planilha::classificar_contas(crate::ia::planilha::Uso { pool, cliente: None, escritorio: None, importacao: None }, ia, &atividade, &l.chaves).await?;
    Ok(planilha::montar(&l, &classes, 1))
}

/// Arquivos do conjunto (cada um com o seu `.gabarito.json`), em ordem.
pub fn conjunto(pasta: &std::path::Path) -> Result<Vec<(Gabarito, Vec<u8>)>, String> {
    let mut nomes: Vec<_> = std::fs::read_dir(pasta)
        .map_err(|e| format!("{}: {e}", pasta.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".gabarito.json"))
        .collect();
    nomes.sort();
    nomes
        .into_iter()
        .map(|p| {
            let g: Gabarito = serde_json::from_slice(&std::fs::read(&p).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", p.display()))?;
            let bytes = std::fs::read(pasta.join(&g.arquivo)).map_err(|e| format!("{}: {e}", g.arquivo))?;
            Ok((g, bytes))
        })
        .collect()
}

pub fn avaliar_regras(pasta: &std::path::Path) -> Result<Resumo, String> {
    let notas = conjunto(pasta)?
        .into_iter()
        .map(|(g, bytes)| match ler_por_regras(&g.arquivo, &bytes) {
            Ok(m) => pontuar(&g, &m),
            Err(e) => Nota { arquivo: g.arquivo.clone(), dificuldade: g.dificuldade.clone(), empresas_esperadas: g.empresas.len(), meses: g.empresas.iter().map(|e| e.meses.len()).sum(), grupos: g.empresas.iter().map(|e| e.grupos.len()).sum(), erro: Some(e), ..Default::default() },
        })
        .collect();
    Ok(Resumo::de("regras", notas))
}
