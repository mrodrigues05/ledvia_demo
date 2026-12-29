//! Checklist de fechamento: o que precisa estar feito para fechar o mês de um
//! cliente, com prazo em dia útil, responsável e o valor em reais em jogo.
//!
//! Itens **automáticos** têm a situação calculada em código a cada leitura, a
//! partir do que a base já sabe (fontes, duplicidades, categorias, plano de
//! contas, conciliação, conferência dos dados, balancete, pedidos ao cliente e
//! o próprio fechamento). Ninguém marca "feito" num item automático que ainda
//! falha: dá para aceitar com ressalva ou dizer que não se aplica, sempre com
//! nota. Itens **manuais** (folha, guias, provisões…) são marcados pela equipe.
//!
//! O modelo é do escritório (sócio edita); cada cliente × mês ganha os itens do
//! modelo na primeira leitura, e itens avulsos podem ser somados ao mês.

use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use motor::calendario::prazo_dia_util;

/// Conferências automáticas: (chave, título, descrição, dia útil do prazo).
pub const AUTOMATICAS: [(&str, &str, &str, i64); 11] = [
    ("fontes", "Dados das fontes em dia", "Todas as fontes sincronizadas, sem erro e sem atraso.", 1),
    ("duplicidades", "Duplicidades resolvidas", "Lançamentos repetidos na mesma fonte ou iguais vindos de fontes diferentes, decididos um a um.", 2),
    ("categorias", "Lançamentos do mês com categoria", "Nenhum lançamento da competência sem categoria.", 2),
    ("plano_contas", "Categorias classificadas na DRE", "Toda categoria usada no mês tem a sua linha da DRE.", 3),
    ("conciliacao", "Extrato bancário conciliado", "Cada movimento do extrato do mês ligado a um lançamento.", 3),
    ("qualidade", "Conferência dos dados sem achados", "A conferência de qualidade da última leitura não deixou achados de gravidade alta ou média.", 3),
    ("contabil", "Balancete fecha", "Partidas dobradas, ativo = passivo + PL + resultado, resultado = DRE, Clientes e Fornecedores = títulos em aberto, e nada pendente de classificação contábil.", 4),
    ("papeis", "Papéis de trabalho revisados", "Cada conta do ativo, passivo e PL conciliada com o documento, preparada e revisada por outra pessoa.", 4),
    ("pedidos", "Pendências com o cliente respondidas", "Nenhum pedido de documento ou explicação enviado ao cliente sem resposta.", 4),
    ("fechamento_gerado", "Fechamento gerado e com números conferidos", "O rascunho do fechamento existe e todo número do texto bate com o motor.", 5),
    ("fechamento_revisado", "Fechamento revisado e liberado ao cliente", "O contador revisou o fechamento: ele vira o número oficial e o cliente é avisado.", 5),
];

/// Itens manuais do modelo inicial: (título, descrição, dia útil).
const MANUAIS_PADRAO: [(&str, &str, i64); 3] = [
    ("Conferir folha de pagamento e encargos", "Folha, pró-labore, INSS e FGTS do mês batem com os lançamentos.", 3),
    ("Conferir guias de impostos do mês", "DAS, DARF e GPS apurados, pagos ou provisionados.", 4),
    ("Registrar provisões e ajustes do mês", "Férias, 13º, depreciação e outros ajustes de competência.", 4),
];

fn chave_conhecida(c: &str) -> bool {
    AUTOMATICAS.iter().any(|(k, ..)| *k == c)
}

// ---------- medidas e avaliação (sem I/O) ----------

/// O que a base diz sobre o mês do cliente, já medido.
#[derive(Debug, Clone, Default)]
pub struct Medidas {
    /// Fontes com erro ou desatualizadas (nome e mensagem).
    pub fontes_com_problema: Vec<String>,
    pub duplicidades: (i64, i64),
    pub sem_categoria: (i64, i64),
    /// Categorias usadas no mês sem linha da DRE (nomes) e o R$ delas.
    pub nao_classificadas: (Vec<String>, i64),
    /// Movimentos do extrato do mês sem lançamento; `None` = o cliente não tem extrato nas fontes.
    pub nao_conciliados: Option<(i64, i64, i64)>,
    /// Achados de gravidade alta ou média: (título, centavos).
    pub achados: Vec<(String, i64)>,
    /// A conferência olha o último mês fechado; aqui, qual é ele quando não é o mês do checklist.
    pub conferido_ate: Option<String>,
    /// Conferências do balancete do mês que não fecham: (nome, centavos).
    pub contabil: Vec<(String, i64)>,
    /// Papéis de trabalho do mês (sem base: nenhum).
    pub papeis: Option<crate::papeis::Totais>,
    /// A conta com a maior diferença sem explicação nos papéis: (nome, centavos).
    pub maior_papel: Option<(String, i64)>,
    /// O maior par suspeito com lançamento neste mês: (descrição, centavos).
    pub maior_duplicidade: Option<(String, i64)>,
    /// R$ dos movimentos sem lançamento: (entradas, saídas). Separados: uma transferência aparece nos dois.
    pub nao_conciliados_lados: (i64, i64),
    pub pedidos_abertos: (i64, i64),
    /// Fechamento do mês: (status, números do texto sem origem no motor).
    pub fechamento: Option<(String, i64)>,
}

/// Um item só, com valor que se pode citar sozinho. As somas da conferência podem contar o
/// mesmo dinheiro duas vezes (dois achados, dois papéis, os dois lados de uma transferência).
#[derive(Debug, Clone, PartialEq)]
pub struct Maior {
    pub titulo: String,
    pub centavos: i64,
    pub link: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Verificacao {
    pub ok: bool,
    pub qtd: i64,
    /// R$ em jogo, em centavos. Quando os casos podem falar do mesmo dinheiro (achados da conferência,
    /// balancete, papéis, os dois lados do extrato), é o maior deles, não a soma.
    pub centavos: i64,
    pub detalhe: String,
    /// Onde resolver, na tela.
    pub link: &'static str,
    /// O maior item, para o resumo de revisão. `None`: nada com valor que peça decisão do escritório.
    #[serde(skip)]
    pub maior: Option<Maior>,
}

fn reais(c: i64) -> String {
    motor::util::formatar_reais(c as f64 / 100.0)
}

/// O maior item de uma conferência que não passou.
fn maior(chave: &str, m: &Medidas) -> Option<Maior> {
    let (titulo, centavos, link) = match chave {
        "duplicidades" => m.maior_duplicidade.as_ref().map(|(d, c)| (format!("Possível lançamento em dobro: {d}"), *c, "/fontes"))?,
        "categorias" => ("Lançamentos sem categoria".into(), m.sem_categoria.1, "/saude-dados"),
        "plano_contas" => ("Contas sem linha da DRE".into(), m.nao_classificadas.1, "/plano-contas"),
        "conciliacao" => match m.nao_conciliados_lados {
            (entradas, saidas) if entradas > saidas => ("Entradas do extrato sem lançamento".into(), entradas, "/ajustes"),
            (_, saidas) => ("Saídas do extrato sem lançamento".into(), saidas, "/ajustes"),
        },
        "qualidade" => m.achados.iter().max_by_key(|(_, c)| *c).map(|(t, c)| (t.clone(), *c, "/saude-dados"))?,
        "contabil" => m.contabil.iter().max_by_key(|(_, c)| *c).map(|(t, c)| (format!("Não confere: {t}"), *c, onde_resolver_balancete(t)))?,
        "papeis" => m.maior_papel.as_ref().map(|(n, c)| (format!("{n}: diferença sem explicação"), *c, "/papeis"))?,
        // pedido sem resposta espera o cliente; os outros não têm valor
        _ => return None,
    };
    (centavos > 0).then_some(Maior { titulo, centavos, link })
}

/// Tela que resolve uma conferência do balancete: pagamento sem conta bancária se resolve em
/// Ajustes > Rodar o agente (põe a conta do extrato no título); o resto, na Contabilidade.
pub fn onde_resolver_balancete(nome: &str) -> &'static str {
    if nome == "Pagamentos com conta bancária" { "/ajustes" } else { "/contabilidade" }
}

fn com_valor((titulo, centavos): &(String, i64)) -> String {
    if *centavos > 0 { format!("{titulo} ({})", reais(*centavos)) } else { titulo.clone() }
}

/// Situação de uma conferência automática a partir das medidas.
pub fn avaliar(chave: &str, m: &Medidas) -> Option<Verificacao> {
    let v = |ok: bool, qtd: i64, centavos: i64, detalhe: String, link: &'static str| Some(Verificacao { ok, qtd, centavos, detalhe, link, maior: if ok { None } else { maior(chave, m) } });
    match chave {
        "fontes" => {
            let n = m.fontes_com_problema.len() as i64;
            v(n == 0, n, 0, if n == 0 { "todas as fontes em dia".into() } else { m.fontes_com_problema.join("; ") }, "/fontes")
        }
        "duplicidades" => {
            let (n, c) = m.duplicidades;
            v(n == 0, n, c, if n == 0 { "nenhum par suspeito neste mês sem decisão".into() } else { format!("{} neste mês sem decisão, somando {}", crate::util::qtd(n, "par suspeito", "pares suspeitos"), reais(c)) }, "/fontes")
        }
        "categorias" => {
            let (n, c) = m.sem_categoria;
            v(n == 0, n, c, if n == 0 { "todos os lançamentos do mês têm categoria".into() } else { format!("{} sem categoria, somando {}", crate::util::qtd(n, "lançamento", "lançamentos"), reais(c)) }, "/saude-dados")
        }
        "plano_contas" => {
            let (nomes, c) = &m.nao_classificadas;
            let n = nomes.len() as i64;
            v(n == 0, n, *c, if n == 0 { "todas as categorias do mês têm linha na DRE".into() } else { format!("{} sem linha da DRE ({}): {}", crate::util::qtd(n, "categoria", "categorias"), reais(*c), nomes.join(", ")) }, "/plano-contas")
        }
        "conciliacao" => match m.nao_conciliados {
            // sem extrato não há o que conciliar, mas também não está feito: a situação vira "sem extrato"
            None => v(false, 0, 0, "sem extrato: o cliente não tem extrato bancário nas fontes".into(), "/fontes"),
            Some((0, _, _)) => v(false, 0, 0, "o extrato do mês ainda não chegou".into(), "/fontes"),
            Some((_, 0, _)) => v(true, 0, 0, "todos os movimentos do extrato do mês conciliados".into(), "/fontes"),
            // entradas e saídas à parte: uma transferência entre contas aparece nos dois lados
            Some((total, n, _)) => {
                let (entradas, saidas) = m.nao_conciliados_lados;
                v(false, n, entradas.max(saidas), format!("{n} de {} do extrato sem lançamento: {} de entradas e {} de saídas", crate::util::qtd(total, "movimento", "movimentos"), reais(entradas), reais(saidas)), "/fontes")
            }
        },
        "qualidade" => {
            let n = m.achados.len() as i64;
            let c = m.achados.iter().map(|(_, c)| *c).max().unwrap_or(0);
            let nada = match &m.conferido_ate {
                None => "sem achados de gravidade alta ou média neste mês".into(),
                Some(u) => format!("sem achados neste mês; valor fora do padrão e mês incompleto a Ledvia confere só no último mês fechado ({})", motor::simples::mes_br(u)),
            };
            v(n == 0, n, c, if n == 0 { nada } else { m.achados.iter().map(com_valor).collect::<Vec<_>>().join("; ") }, "/saude-dados")
        }
        "contabil" => {
            let n = m.contabil.len() as i64;
            let c = m.contabil.iter().map(|(_, c)| *c).max().unwrap_or(0);
            v(n == 0, n, c, if n == 0 { "todas as conferências do balancete fecham".into() } else { m.contabil.iter().map(com_valor).collect::<Vec<_>>().join("; ") }, m.contabil.iter().max_by_key(|(_, c)| *c).map_or("/contabilidade", |(t, _)| onde_resolver_balancete(t)))
        }
        "papeis" => match &m.papeis {
            None => v(true, 0, 0, "nenhuma conta patrimonial com saldo no mês".into(), "/papeis"),
            Some(t) => {
                let falta = (t.contas - t.revisadas) as i64;
                let detalhe = if falta == 0 {
                    format!("{} revisadas", crate::util::qtd(t.contas, "conta", "contas"))
                } else {
                    let mut partes = vec![format!("{falta} de {} sem revisão", crate::util::qtd(t.contas, "conta", "contas"))];
                    if t.com_diferenca > 0 {
                        partes.push(format!("{} com diferença", t.com_diferenca));
                    }
                    if t.sem_suporte > 0 {
                        partes.push(format!("{} sem documento", t.sem_suporte));
                    }
                    if t.desatualizadas > 0 {
                        partes.push(format!("{} desatualizadas", t.desatualizadas));
                    }
                    if t.maior_nao_explicada > 0 {
                        partes.push(format!("a maior diferença sem explicação é de {}", reais(t.maior_nao_explicada)));
                    }
                    partes.join("; ")
                };
                v(falta == 0, falta, t.maior_nao_explicada, detalhe, "/papeis")
            }
        },
        "pedidos" => {
            let (n, c) = m.pedidos_abertos;
            v(n == 0, n, c, if n == 0 { "nenhum pedido ao cliente sem resposta".into() } else { format!("{} sem resposta, somando {}", crate::util::qtd(n, "pedido", "pedidos"), reais(c)) }, "/pendencias")
        }
        "fechamento_gerado" => match &m.fechamento {
            None => v(false, 0, 0, "o fechamento do mês ainda não foi gerado".into(), "/fechamento"),
            Some((_, 0)) => v(true, 0, 0, "fechamento gerado; todos os números do texto batem com o motor".into(), "/fechamento"),
            Some((_, n)) => v(false, *n, 0, format!("{} do texto sem origem no motor", crate::util::qtd(*n, "número", "números")), "/fechamento"),
        },
        "fechamento_revisado" => match &m.fechamento {
            Some((s, _)) if s == "revisado" => v(true, 0, 0, "fechamento revisado e liberado ao cliente".into(), "/fechamento"),
            Some(_) => v(false, 0, 0, "fechamento em rascunho, aguardando revisão".into(), "/fechamento"),
            None => v(false, 0, 0, "o fechamento do mês ainda não foi gerado".into(), "/fechamento"),
        },
        _ => None,
    }
}

// ---------- itens ----------

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: i64,
    pub titulo: String,
    pub descricao: Option<String>,
    pub automatica: Option<String>,
    pub prazo: String,
    pub ordem: i64,
    pub avulso: bool,
    pub responsavel_id: Option<i64>,
    pub responsavel: Option<String>,
    /// Gravado: pendente | feito | nao_se_aplica.
    pub status: String,
    /// Efetivo: feito | pendente | nao_se_aplica | ressalva (automático que falha, aceito com nota).
    pub situacao: &'static str,
    pub atrasado: bool,
    pub concluido_por: Option<String>,
    pub concluido_em: Option<String>,
    pub nota: Option<String>,
    pub verificacao: Option<Verificacao>,
    /// Item da transição da reforma (último mês de PIS/Cofins): a chave.
    pub transicao: Option<String>,
    /// O valor em jogo num item da transição, com a conta (calculado no motor).
    pub estimativa: Option<motor::transicao::Estimativa>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Progresso {
    pub total: usize,
    pub concluidos: usize,
    pub atrasados: usize,
    /// O item pendente de maior valor. Não há total: dois itens podem falar do mesmo dinheiro.
    pub maior_pendente: Option<MaiorPendente>,
    /// Menor prazo entre os itens pendentes.
    pub proximo_prazo: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MaiorPendente {
    pub titulo: String,
    pub centavos: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Pessoa {
    pub id: i64,
    pub nome: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Checklist {
    pub cliente_id: i64,
    pub competencia: String,
    pub itens: Vec<Item>,
    pub progresso: Progresso,
    /// Quem pode ser responsável (sócios e analistas ativos do escritório).
    pub equipe: Vec<Pessoa>,
}

/// Situação de um item automático: "sem extrato" na conciliação de quem não mandou extrato
/// (não conta como feito nem como atrasado); o resto segue [`situacao`].
pub fn situacao_do_item(chave: Option<&str>, status: &str, verificacao: Option<&Verificacao>, m: &Medidas) -> &'static str {
    if chave == Some("conciliacao") && m.nao_conciliados.is_none() && status == "pendente" {
        return "sem_extrato";
    }
    situacao(status, verificacao)
}

/// Situação efetiva a partir do gravado e da verificação automática.
pub fn situacao(status: &str, verificacao: Option<&Verificacao>) -> &'static str {
    match (status, verificacao) {
        ("nao_se_aplica", _) => "nao_se_aplica",
        (_, Some(v)) if v.ok => "feito",
        ("feito", Some(_)) => "ressalva",
        ("feito", None) => "feito",
        _ => "pendente",
    }
}

pub fn progresso(itens: &[Item]) -> Progresso {
    let pendentes: Vec<&Item> = itens.iter().filter(|i| i.situacao == "pendente").collect();
    Progresso {
        total: itens.len(),
        concluidos: itens.iter().filter(|i| !matches!(i.situacao, "pendente" | "sem_extrato")).count(),
        atrasados: pendentes.iter().filter(|i| i.atrasado).count(),
        maior_pendente: pendentes
            .iter()
            .filter_map(|i| Some(MaiorPendente { titulo: i.titulo.clone(), centavos: i.verificacao.as_ref()?.centavos }))
            .filter(|m| m.centavos > 0)
            // no empate fica o primeiro do checklist
            .rev()
            .max_by_key(|m| m.centavos),
        proximo_prazo: pendentes.iter().map(|i| i.prazo.clone()).min(),
    }
}

// ---------- modelo do escritório ----------

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ItemModelo {
    #[serde(default)]
    pub id: Option<i64>,
    pub titulo: String,
    #[serde(default)]
    pub descricao: Option<String>,
    #[serde(default)]
    pub automatica: Option<String>,
    pub dia_util: i64,
    #[serde(default)]
    pub ordem: i64,
    #[serde(default = "verdadeiro")]
    pub ativo: bool,
}

fn verdadeiro() -> bool {
    true
}

#[derive(Debug, thiserror::Error)]
pub enum ErroChecklist {
    #[error("{0}")]
    Invalido(String),
    #[error("item não encontrado")]
    NaoEncontrado,
    #[error(transparent)]
    Banco(#[from] sqlx::Error),
}

/// Cria o modelo inicial do escritório, se ele ainda não tem nenhum.
pub async fn garantir_modelo(pool: &SqlitePool, escritorio_id: i64) -> Result<(), sqlx::Error> {
    let tem: Option<i64> = sqlx::query_scalar("SELECT 1 FROM checklist_modelo WHERE escritorio_id = ? LIMIT 1").bind(escritorio_id).fetch_optional(pool).await?;
    if tem.is_some() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    let mut itens: Vec<(Option<&str>, &str, &str, i64)> = AUTOMATICAS.iter().map(|(k, t, d, du)| (Some(*k), *t, *d, *du)).collect();
    // os manuais entram antes do fechamento (que é o último passo)
    let pos = itens.iter().position(|(k, ..)| *k == Some("fechamento_gerado")).unwrap_or(itens.len());
    for (i, (t, d, du)) in MANUAIS_PADRAO.iter().enumerate() {
        itens.insert(pos + i, (None, t, d, *du));
    }
    for (ordem, (k, t, d, du)) in itens.into_iter().enumerate() {
        sqlx::query("INSERT INTO checklist_modelo (escritorio_id, titulo, descricao, automatica, dia_util, ordem) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(escritorio_id)
            .bind(t)
            .bind(d)
            .bind(k)
            .bind(du)
            .bind(ordem as i64 * 10)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

pub async fn modelo(pool: &SqlitePool, escritorio_id: i64) -> Result<Vec<ItemModelo>, sqlx::Error> {
    garantir_modelo(pool, escritorio_id).await?;
    // conferência automática nova chega aos modelos que já existiam, antes do fechamento
    let tem: Vec<String> = sqlx::query_scalar("SELECT automatica FROM checklist_modelo WHERE escritorio_id = ? AND automatica IS NOT NULL").bind(escritorio_id).fetch_all(pool).await?;
    for (k, t, d, du) in AUTOMATICAS.iter().filter(|(k, ..)| !tem.iter().any(|t| t == k)) {
        sqlx::query(
            "INSERT INTO checklist_modelo (escritorio_id, titulo, descricao, automatica, dia_util, ordem)
             VALUES (?1, ?2, ?3, ?4, ?5, COALESCE((SELECT ordem FROM checklist_modelo WHERE escritorio_id = ?1 AND automatica = 'fechamento_gerado'), 1000) - 5)",
        )
        .bind(escritorio_id)
        .bind(t)
        .bind(d)
        .bind(k)
        .bind(du)
        .execute(pool)
        .await?;
    }
    sqlx::query_as("SELECT id, titulo, descricao, automatica, dia_util, ordem, ativo FROM checklist_modelo WHERE escritorio_id = ? ORDER BY ordem, id")
        .bind(escritorio_id)
        .fetch_all(pool)
        .await
}

/// Salva o modelo inteiro: itens com `id` são atualizados, sem `id` criados,
/// os que faltam são desativados (automáticos) ou apagados (manuais). Os itens
/// já criados nos meses seguem; os pendentes acompanham título, descrição e prazo.
pub async fn salvar_modelo(pool: &SqlitePool, escritorio_id: i64, itens: &[ItemModelo]) -> Result<Vec<ItemModelo>, ErroChecklist> {
    garantir_modelo(pool, escritorio_id).await?;
    if itens.len() > 60 {
        return Err(ErroChecklist::Invalido("no máximo 60 itens no modelo".into()));
    }
    for i in itens {
        if i.titulo.trim().is_empty() || i.titulo.chars().count() > 120 {
            return Err(ErroChecklist::Invalido("cada item precisa de um título de até 120 caracteres".into()));
        }
        if !(1..=22).contains(&i.dia_util) {
            return Err(ErroChecklist::Invalido("o prazo vai do 1º ao 22º dia útil".into()));
        }
    }
    let atuais = modelo(pool, escritorio_id).await?;
    let mut tx = pool.begin().await?;
    let mut mantidos = Vec::new();
    for (pos, i) in itens.iter().enumerate() {
        let ordem = pos as i64 * 10;
        match i.id.and_then(|id| atuais.iter().find(|a| a.id == Some(id))) {
            Some(atual) => {
                // a chave automática não muda: só título, descrição, prazo, ordem e se está ativo
                sqlx::query("UPDATE checklist_modelo SET titulo = ?, descricao = ?, dia_util = ?, ordem = ?, ativo = ? WHERE id = ? AND escritorio_id = ?")
                    .bind(i.titulo.trim())
                    .bind(i.descricao.as_deref().map(str::trim).filter(|d| !d.is_empty()))
                    .bind(i.dia_util)
                    .bind(ordem)
                    .bind(i.ativo)
                    .bind(atual.id)
                    .bind(escritorio_id)
                    .execute(&mut *tx)
                    .await?;
                mantidos.push(atual.id.unwrap_or_default());
            }
            None => {
                if i.automatica.as_deref().is_some_and(|k| !chave_conhecida(k) || atuais.iter().any(|a| a.automatica.as_deref() == Some(k))) {
                    return Err(ErroChecklist::Invalido("conferência automática desconhecida ou repetida".into()));
                }
                let id: i64 = sqlx::query_scalar(
                    "INSERT INTO checklist_modelo (escritorio_id, titulo, descricao, automatica, dia_util, ordem, ativo) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id",
                )
                .bind(escritorio_id)
                .bind(i.titulo.trim())
                .bind(i.descricao.as_deref().map(str::trim).filter(|d| !d.is_empty()))
                .bind(&i.automatica)
                .bind(i.dia_util)
                .bind(ordem)
                .bind(i.ativo)
                .fetch_one(&mut *tx)
                .await?;
                mantidos.push(id);
            }
        }
    }
    for a in atuais.iter().filter(|a| !mantidos.contains(&a.id.unwrap_or_default())) {
        if a.automatica.is_some() {
            sqlx::query("UPDATE checklist_modelo SET ativo = 0 WHERE id = ?").bind(a.id).execute(&mut *tx).await?;
        } else {
            sqlx::query("DELETE FROM checklist_modelo WHERE id = ?").bind(a.id).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(modelo(pool, escritorio_id).await?)
}

// ---------- itens do mês ----------

async fn escritorio_do_cliente(pool: &SqlitePool, cliente_id: i64) -> Result<Option<i64>, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, Option<i64>>("SELECT escritorio_id FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?.flatten())
}

/// Cria os itens do modelo que faltam no mês do cliente e acerta os pendentes.
pub async fn materializar(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: NaiveDate) -> Result<(), ErroChecklist> {
    let Some(esc) = escritorio_do_cliente(pool, cliente_id).await? else { return Ok(()) };
    let modelo = modelo(pool, esc).await?;
    let mut tx = pool.begin().await?;
    for m in &modelo {
        let prazo = prazo_dia_util(competencia, m.dia_util as u32).ok_or_else(|| ErroChecklist::Invalido("competência inválida; use AAAA-MM".into()))?.to_string();
        if m.ativo {
            sqlx::query(
                "INSERT INTO checklist_itens (cliente_id, competencia, modelo_id, titulo, descricao, automatica, prazo, ordem)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT (cliente_id, competencia, modelo_id) WHERE modelo_id IS NOT NULL DO UPDATE SET
                   titulo = excluded.titulo, descricao = excluded.descricao, prazo = excluded.prazo, ordem = excluded.ordem
                 WHERE checklist_itens.status = 'pendente'",
            )
            .bind(cliente_id)
            .bind(competencia)
            .bind(m.id)
            .bind(&m.titulo)
            .bind(&m.descricao)
            .bind(&m.automatica)
            .bind(prazo)
            .bind(m.ordem)
            .execute(&mut *tx)
            .await?;
        } else {
            // desativado no modelo: some do mês, a menos que alguém já tenha mexido no item
            sqlx::query(
                "DELETE FROM checklist_itens WHERE cliente_id = ? AND competencia = ? AND modelo_id = ?
                   AND status = 'pendente' AND nota IS NULL AND responsavel_id IS NULL",
            )
            .bind(cliente_id)
            .bind(competencia)
            .bind(m.id)
            .execute(&mut *tx)
            .await?;
        }
    }
    // transição da reforma: itens criados pelo código, antes do fechamento
    let itens_transicao = match base_transicao(pool, cliente_id, competencia, hoje).await? {
        Some(b) => motor::transicao::itens(&b),
        None => vec![],
    };
    if !itens_transicao.is_empty() {
        let ordem_fechamento: Option<i64> = sqlx::query_scalar("SELECT ordem FROM checklist_itens WHERE cliente_id = ? AND competencia = ? AND automatica = 'fechamento_gerado'")
            .bind(cliente_id)
            .bind(competencia)
            .fetch_optional(&mut *tx)
            .await?;
        let inicio = ordem_fechamento.map(|o| o - 9).unwrap_or(1000);
        for (k, it) in itens_transicao.iter().enumerate() {
            let prazo = prazo_dia_util(competencia, it.dia_util).ok_or_else(|| ErroChecklist::Invalido("competência inválida; use AAAA-MM".into()))?.to_string();
            sqlx::query(
                "INSERT INTO checklist_itens (cliente_id, competencia, titulo, descricao, prazo, ordem, transicao)
                 VALUES (?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT (cliente_id, competencia, transicao) WHERE transicao IS NOT NULL DO UPDATE SET
                   titulo = excluded.titulo, descricao = excluded.descricao, prazo = excluded.prazo, ordem = excluded.ordem
                 WHERE checklist_itens.status = 'pendente'",
            )
            .bind(cliente_id)
            .bind(competencia)
            .bind(&it.titulo)
            .bind(&it.descricao)
            .bind(prazo)
            .bind(inicio + k as i64)
            .bind(it.chave)
            .execute(&mut *tx)
            .await?;
        }
    }
    // item da transição que deixou de valer (mudou o regime, a receita de serviços zerou): sai se ninguém mexeu
    let chaves: Vec<&str> = itens_transicao.iter().map(|i| i.chave).collect();
    sqlx::query(
        "DELETE FROM checklist_itens WHERE cliente_id = ? AND competencia = ? AND transicao IS NOT NULL
           AND transicao NOT IN (SELECT value FROM json_each(?))
           AND status = 'pendente' AND nota IS NULL AND responsavel_id IS NULL",
    )
    .bind(cliente_id)
    .bind(competencia)
    .bind(serde_json::to_string(&chaves).unwrap_or_else(|_| "[]".into()))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Os números do mês para os itens da transição (só o último mês de PIS/Cofins, Lucro Presumido ou Real).
/// Receita, serviços e compras com crédito do próprio mês, depois que ele termina; antes disso
/// (mês pela metade) ou sem receita nele, a média dos 3 últimos meses terminados com receita.
pub async fn base_transicao(pool: &SqlitePool, cliente_id: i64, competencia: &str, hoje: NaiveDate) -> Result<Option<motor::transicao::Base>, sqlx::Error> {
    let regime: Option<String> = sqlx::query_scalar::<_, Option<String>>("SELECT regime_tributario FROM clientes WHERE id = ?").bind(cliente_id).fetch_optional(pool).await?.flatten();
    if !motor::transicao::aplica(competencia, regime.as_deref()) {
        return Ok(None);
    }
    // por mês: receita bruta, receita de serviços e compras com crédito (sem folha), em centavos
    let linhas: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT a.competencia, a.tipo, c.grupo_dre, c.nome, SUM(a.centavos) FROM agregado_mensal a JOIN categorias c ON c.id = a.categoria_id
         WHERE a.cliente_id = ? AND a.competencia <= ? AND a.qtd > 0
           AND ((a.tipo = 'receita' AND c.grupo_dre = 'receita_bruta')
             OR (a.tipo = 'despesa' AND c.grupo_dre IN ('custos', 'despesas_operacionais', 'outras_despesas')))
         GROUP BY a.competencia, a.tipo, c.grupo_dre, c.nome",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    let mut meses: std::collections::BTreeMap<String, (i64, i64, i64)> = std::collections::BTreeMap::new();
    for (mes, tipo, _grupo, nome, c) in linhas {
        let e = meses.entry(mes).or_default();
        if tipo == "receita" {
            e.0 += c.abs();
            if nome.to_lowercase().contains("servi") {
                e.1 += c.abs();
            }
        } else if !motor::simples::e_folha(&nome) {
            e.2 += c.abs();
        }
    }
    let terminou = crate::util::somar_meses(competencia, 1)
        .and_then(|m| NaiveDate::parse_from_str(&format!("{m}-01"), "%Y-%m-%d").ok())
        .is_some_and(|inicio_seguinte| hoje >= inicio_seguinte);
    let por_que = if terminou { "ainda sem receita" } else { "ainda não terminou" };
    let (usados, origem): (Vec<(i64, i64, i64)>, String) = match meses.get(competencia) {
        Some(m) if m.0 > 0 && terminou => (vec![*m], motor::transicao::mes_extenso(competencia)),
        _ => {
            // mês em andamento fica fora da média: pela metade, puxaria o valor para baixo
            let mes_atual = hoje.format("%Y-%m").to_string();
            let antes: Vec<(&String, &(i64, i64, i64))> = meses.iter().filter(|(m, v)| m.as_str() < competencia && m.as_str() < mes_atual.as_str() && v.0 > 0).collect();
            let ultimos: Vec<_> = antes.iter().rev().take(3).rev().collect();
            if ultimos.is_empty() {
                return Ok(None);
            }
            let ate = motor::transicao::mes_extenso(ultimos[ultimos.len() - 1].0);
            let mut de = motor::transicao::mes_extenso(ultimos[0].0);
            // mesmo ano: "setembro a novembro de 2026"
            if let Some(ano) = ate.rsplit(' ').next()
                && de.ends_with(&format!(" de {ano}"))
            {
                de.truncate(de.len() - ano.len() - 4);
            }
            let rotulo = if ultimos.len() == 1 {
                format!("{de} ({} {por_que})", motor::transicao::mes_extenso(competencia))
            } else {
                format!("média de {de} a {ate} ({} {por_que})", motor::transicao::mes_extenso(competencia))
            };
            (ultimos.iter().map(|(_, v)| **v).collect(), rotulo)
        }
    };
    let n = usados.len() as f64;
    let media = |f: fn(&(i64, i64, i64)) -> i64| (usados.iter().map(f).sum::<i64>() as f64 / n).round() / 100.0;
    Ok(Some(motor::transicao::Base {
        regime: regime.unwrap_or_default(),
        receita: media(|v| v.0),
        servicos: media(|v| v.1),
        compras_credito: media(|v| v.2),
        origem,
        parametros: motor::reforma::Parametros::default(),
    }))
}

/// Mede, na base, o que as conferências automáticas precisam saber do mês.
pub async fn medir(pool: &SqlitePool, cliente_id: i64, competencia: &str, agora: NaiveDateTime) -> Result<Medidas, sqlx::Error> {
    let ini = format!("{competencia}-01");
    let fim = crate::util::somar_meses(competencia, 1).map(|m| format!("{m}-01")).unwrap_or_else(|| "9999".into());
    let mut m = Medidas {
        fontes_com_problema: crate::agenda::saude(pool, cliente_id, agora)
            .await?
            .into_iter()
            .filter(|f| matches!(f.estado, "com_erro" | "desatualizada"))
            .map(|f| format!("{}: {}", f.nome, f.mensagem))
            .collect(),
        ..Default::default()
    };
    let dups = crate::duplicidades::listar_do_mes(pool, cliente_id, Some(competencia), 1000).await?;
    m.maior_duplicidade = dups
        .iter()
        .max_by(|x, y| x.a.valor.total_cmp(&y.a.valor))
        .map(|p| (p.a.descricao.clone().or_else(|| p.b.descricao.clone()).unwrap_or_else(|| p.tipo.clone()), (p.a.valor * 100.0).round() as i64));
    // o mesmo lançamento em três fontes dá três pares: cada valor a mais conta uma vez
    let a_mais: std::collections::HashMap<i64, i64> = dups.iter().map(|p| (if p.mesma_fonte { p.b.id } else { p.a.id }, (p.a.valor * 100.0).round() as i64)).collect();
    m.duplicidades = (dups.len() as i64, a_mais.values().sum());
    m.sem_categoria = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(CAST(ROUND(valor * 100) AS INTEGER)), 0) FROM lancamentos
         WHERE cliente_id = ? AND status <> 'cancelado' AND categoria_id IS NULL AND data_competencia >= ? AND data_competencia < ?",
    )
    .bind(cliente_id)
    .bind(&ini)
    .bind(&fim)
    .fetch_one(pool)
    .await?;
    let tem_extrato: Option<i64> = sqlx::query_scalar("SELECT 1 FROM movimentos_bancarios WHERE cliente_id = ? AND origem = 'banco' LIMIT 1").bind(cliente_id).fetch_optional(pool).await?;
    if tem_extrato.is_some() {
        let (total, n, c, entradas): (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(lancamento_id IS NULL), 0), COALESCE(SUM(CASE WHEN lancamento_id IS NULL THEN CAST(ROUND(valor * 100) AS INTEGER) END), 0),
                    COALESCE(SUM(CASE WHEN lancamento_id IS NULL AND tipo = 'credito' THEN CAST(ROUND(valor * 100) AS INTEGER) END), 0)
             FROM movimentos_bancarios WHERE cliente_id = ? AND origem = 'banco' AND data >= ? AND data < ?",
        )
        .bind(cliente_id)
        .bind(&ini)
        .bind(&fim)
        .fetch_one(pool)
        .await?;
        m.nao_conciliados = Some((total, n, c));
        m.nao_conciliados_lados = (entradas, c - entradas);
    }
    m.achados = crate::conferencia::ultima(pool, cliente_id)
        .await?
        .achados
        .into_iter()
        .filter(|a| matches!(a.gravidade.as_str(), "alta" | "media") && a.do_mes(competencia))
        .map(|a| (a.titulo, a.centavos))
        .collect();
    m.conferido_ate = Some(crate::metricas::competencia_padrao(pool, cliente_id).await?).filter(|c| c != competencia);
    // DRE e balancete do mês pelo mesmo resumo que a tela de Contabilidade usa
    if let Some(base) = crate::contabil::resumo(pool, cliente_id).await? {
        let mut nomes: Vec<String> = Vec::new();
        let mut centavos = 0;
        for l in base.livro.lancamentos.iter().filter(|l| l.status != "cancelado" && l.data_competencia.starts_with(competencia)) {
            if let Some(cat) = &l.categoria
                && base.livro.grupo_da_categoria(Some(cat), &l.tipo) == "nao_classificado"
            {
                centavos += l.centavos.abs();
                if !nomes.contains(cat) {
                    nomes.push(cat.clone());
                }
            }
        }
        nomes.sort();
        m.nao_classificadas = (nomes, centavos);
        if let Ok(b) = base.contabilidade.balancete(competencia, competencia, &base.livro) {
            m.contabil = b.conferencias.into_iter().filter(|c| !c.ok).map(|c| (c.nome, (c.valor * 100.0).round() as i64)).collect();
        }
        match crate::papeis::calcular(pool, cliente_id, competencia, &base).await {
            Ok(p) if !p.is_empty() => {
                m.papeis = Some(crate::papeis::totais(&p));
                m.maior_papel = p.iter().filter_map(|x| Some((x.nome.clone(), x.nao_explicada?.abs()))).max_by_key(|x| x.1);
            }
            Ok(_) | Err(crate::papeis::ErroPapel::Invalido(_)) | Err(crate::papeis::ErroPapel::NaoEncontrado) => {}
            Err(crate::papeis::ErroPapel::Banco(e)) => return Err(e),
        }
    }
    m.pedidos_abertos = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM((SELECT CAST(ROUND(COALESCE(SUM(ABS(json_extract(value, '$.valor'))), 0) * 100) AS INTEGER) FROM json_each(itens))), 0)
         FROM pedidos_pendencia WHERE cliente_id = ? AND status = 'enviado'",
    )
    .bind(cliente_id)
    .fetch_one(pool)
    .await?;
    let f: Option<(String, Option<String>)> = sqlx::query_as("SELECT status, verificacao FROM fechamentos WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_optional(pool)
        .await?;
    m.fechamento = f.map(|(status, ver)| {
        let sem_origem = ver
            .and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok())
            .and_then(|v| v["nao_verificados"].as_array().map(|a| a.len() as i64))
            .unwrap_or(0);
        (status, sem_origem)
    });
    Ok(m)
}

type LinhaItem = (i64, String, Option<String>, Option<String>, String, i64, Option<i64>, i64, Option<String>, String, Option<String>, Option<String>, Option<String>, Option<String>);

/// Checklist do mês do cliente, com as conferências automáticas recalculadas.
pub async fn obter(pool: &SqlitePool, cliente_id: i64, competencia: &str, agora: NaiveDateTime) -> Result<Checklist, ErroChecklist> {
    materializar(pool, cliente_id, competencia, agora.date()).await?;
    let medidas = medir(pool, cliente_id, competencia, agora).await?;
    let transicao = base_transicao(pool, cliente_id, competencia, agora.date()).await?.map(|b| motor::transicao::itens(&b)).unwrap_or_default();
    let hoje = agora.date();
    let linhas: Vec<LinhaItem> = sqlx::query_as(
        "SELECT i.id, i.titulo, i.descricao, i.automatica, i.prazo, i.ordem, i.responsavel_id, i.modelo_id IS NULL AND i.transicao IS NULL, u.nome, i.status,
                i.concluido_por, i.concluido_em, i.nota, i.transicao
         FROM checklist_itens i LEFT JOIN usuarios u ON u.id = i.responsavel_id
         WHERE i.cliente_id = ? AND i.competencia = ? ORDER BY i.ordem, i.id",
    )
    .bind(cliente_id)
    .bind(competencia)
    .fetch_all(pool)
    .await?;
    let criado_em: Option<NaiveDate> = sqlx::query_scalar::<_, String>("SELECT substr(criado_em, 1, 10) FROM clientes WHERE id = ?")
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?
        .and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok());
    let itens: Vec<Item> = linhas
        .into_iter()
        .map(|(id, titulo, descricao, automatica, prazo, ordem, responsavel_id, avulso, responsavel, status, concluido_por, concluido_em, nota, chave_transicao)| {
            let verificacao = automatica.as_deref().and_then(|k| avaliar(k, &medidas));
            let sit = situacao_do_item(automatica.as_deref(), &status, verificacao.as_ref(), &medidas);
            // cliente cadastrado depois do prazo não nasce com o item atrasado
            let atrasado = sit == "pendente" && NaiveDate::parse_from_str(&prazo, "%Y-%m-%d").is_ok_and(|p| hoje > p && criado_em.is_none_or(|c| c <= p));
            // conferência automática que passou: a Ledvia conclui, sem precisar de clique
            let (concluido_por, concluido_em) = if sit == "feito" && status == "pendente" { (Some("Ledvia (conferência automática)".into()), None) } else { (concluido_por, concluido_em) };
            let estimativa = chave_transicao.as_deref().and_then(|k| transicao.iter().find(|t| t.chave == k)).and_then(|t| t.estimativa.clone());
            Item {
                id,
                titulo,
                descricao,
                automatica,
                prazo,
                ordem,
                avulso: avulso == 1,
                responsavel_id,
                responsavel,
                status,
                situacao: sit,
                atrasado,
                concluido_por,
                concluido_em,
                nota,
                verificacao,
                transicao: chave_transicao,
                estimativa,
            }
        })
        .collect();
    let progresso = progresso(&itens);
    let equipe = sqlx::query_as(
        "SELECT u.id, u.nome FROM usuarios u JOIN clientes c ON c.escritorio_id = u.escritorio_id
         WHERE c.id = ? AND u.papel IN ('socio', 'analista') AND u.ativo = 1 ORDER BY u.nome",
    )
    .bind(cliente_id)
    .fetch_all(pool)
    .await?;
    Ok(Checklist { cliente_id, competencia: competencia.to_string(), itens, progresso, equipe })
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Alteracao {
    /// pendente | feito | nao_se_aplica
    pub status: Option<String>,
    /// `Some(None)` tira o responsável.
    #[serde(default, deserialize_with = "talvez_nulo")]
    pub responsavel_id: Option<Option<i64>>,
    pub nota: Option<String>,
}

fn talvez_nulo<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i64>>, D::Error> {
    Ok(Some(Option::<i64>::deserialize(d)?))
}

/// Muda situação, responsável ou nota de um item do mês.
pub async fn alterar(pool: &SqlitePool, cliente_id: i64, item_id: i64, a: &Alteracao, usuario: &str, agora: NaiveDateTime) -> Result<(), ErroChecklist> {
    let atual: Option<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT competencia, automatica, nota FROM checklist_itens WHERE id = ? AND cliente_id = ?").bind(item_id).bind(cliente_id).fetch_optional(pool).await?;
    let Some((competencia, automatica, nota_atual)) = atual else { return Err(ErroChecklist::NaoEncontrado) };
    let nota = match &a.nota {
        Some(n) if n.chars().count() > 1000 => return Err(ErroChecklist::Invalido("nota de até 1000 caracteres".into())),
        Some(n) => Some(n.trim().to_string()).filter(|n| !n.is_empty()),
        None => nota_atual,
    };
    if let Some(Some(r)) = a.responsavel_id {
        let ok: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM usuarios u JOIN clientes c ON c.escritorio_id = u.escritorio_id
             WHERE u.id = ? AND c.id = ? AND u.papel IN ('socio', 'analista') AND u.ativo = 1",
        )
        .bind(r)
        .bind(cliente_id)
        .fetch_optional(pool)
        .await?;
        if ok.is_none() {
            return Err(ErroChecklist::Invalido("responsável precisa ser alguém da equipe do escritório".into()));
        }
    }
    if let Some(s) = &a.status {
        if !matches!(s.as_str(), "pendente" | "feito" | "nao_se_aplica") {
            return Err(ErroChecklist::Invalido("situação deve ser pendente, feito ou nao_se_aplica".into()));
        }
        if s == "nao_se_aplica" && nota.is_none() {
            return Err(ErroChecklist::Invalido("diga na nota por que o item não se aplica".into()));
        }
        if s == "feito"
            && let Some(k) = automatica.as_deref()
        {
            let medidas = medir(pool, cliente_id, &competencia, agora).await?;
            if avaliar(k, &medidas).is_some_and(|v| !v.ok) && nota.is_none() {
                return Err(ErroChecklist::Invalido("a conferência automática ainda não passa: para aceitar com ressalva, explique na nota".into()));
            }
        }
    }
    let concluindo = a.status.as_deref().map(|s| s != "pendente");
    sqlx::query(
        "UPDATE checklist_itens SET
           status = COALESCE(?1, status),
           responsavel_id = CASE WHEN ?2 THEN ?3 ELSE responsavel_id END,
           nota = ?4,
           concluido_por = CASE WHEN ?5 IS NULL THEN concluido_por WHEN ?5 THEN ?6 ELSE NULL END,
           concluido_em = CASE WHEN ?5 IS NULL THEN concluido_em WHEN ?5 THEN ?7 ELSE NULL END
         WHERE id = ?8 AND cliente_id = ?9",
    )
    .bind(&a.status)
    .bind(a.responsavel_id.is_some())
    .bind(a.responsavel_id.flatten())
    .bind(nota)
    .bind(concluindo)
    .bind(usuario)
    .bind(agora.format("%Y-%m-%d %H:%M:%S").to_string())
    .bind(item_id)
    .bind(cliente_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Item avulso, só neste mês (ex.: "baixar o contrato de empréstimo novo").
pub async fn criar_avulso(pool: &SqlitePool, cliente_id: i64, competencia: &str, titulo: &str, prazo: Option<&str>) -> Result<i64, ErroChecklist> {
    let titulo = titulo.trim();
    if titulo.is_empty() || titulo.chars().count() > 120 {
        return Err(ErroChecklist::Invalido("título de 1 a 120 caracteres".into()));
    }
    let prazo = match prazo.filter(|p| !p.trim().is_empty()) {
        Some(p) => NaiveDate::parse_from_str(p.trim(), "%Y-%m-%d").map_err(|_| ErroChecklist::Invalido("prazo inválido; use AAAA-MM-DD".into()))?,
        None => prazo_dia_util(competencia, 5).ok_or_else(|| ErroChecklist::Invalido("competência inválida; use AAAA-MM".into()))?,
    };
    materializar(pool, cliente_id, competencia, chrono::Local::now().date_naive()).await?;
    let ordem: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(ordem), 0) + 10 FROM checklist_itens WHERE cliente_id = ? AND competencia = ?")
        .bind(cliente_id)
        .bind(competencia)
        .fetch_one(pool)
        .await?;
    Ok(sqlx::query_scalar("INSERT INTO checklist_itens (cliente_id, competencia, titulo, prazo, ordem) VALUES (?, ?, ?, ?, ?) RETURNING id")
        .bind(cliente_id)
        .bind(competencia)
        .bind(titulo)
        .bind(prazo.to_string())
        .bind(ordem)
        .fetch_one(pool)
        .await?)
}

/// Apaga um item avulso (os do modelo não se apagam: diga que não se aplica).
pub async fn remover_avulso(pool: &SqlitePool, cliente_id: i64, item_id: i64) -> Result<(), ErroChecklist> {
    let r = sqlx::query("DELETE FROM checklist_itens WHERE id = ? AND cliente_id = ? AND modelo_id IS NULL AND transicao IS NULL").bind(item_id).bind(cliente_id).execute(pool).await?;
    if r.rows_affected() == 0 {
        return Err(ErroChecklist::Invalido("só itens avulsos podem ser apagados; nos do modelo, use \"não se aplica\"".into()));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct ResumoCliente {
    pub cliente_id: i64,
    pub cliente: String,
    pub progresso: Progresso,
    /// Títulos dos itens pendentes, na ordem do checklist.
    pub pendentes: Vec<String>,
}

/// Checklist do mês de toda a carteira: o que falta em cada cliente, o mais atrasado primeiro.
pub async fn carteira(pool: &SqlitePool, clientes: &[i64], competencia: &str, agora: NaiveDateTime) -> Result<Vec<ResumoCliente>, ErroChecklist> {
    let nomes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE id IN (SELECT value FROM json_each(?)) ORDER BY nome")
        .bind(serde_json::to_string(clientes).unwrap_or_default())
        .fetch_all(pool)
        .await?;
    let mut saida = Vec::with_capacity(nomes.len());
    for (id, nome) in nomes {
        let c = obter(pool, id, competencia, agora).await?;
        let pendentes = c.itens.iter().filter(|i| i.situacao == "pendente").map(|i| i.titulo.clone()).collect();
        saida.push(ResumoCliente { cliente_id: id, cliente: nome, progresso: c.progresso, pendentes });
    }
    saida.sort_by(|a, b| {
        b.progresso
            .atrasados
            .cmp(&a.progresso.atrasados)
            .then((a.progresso.concluidos * 1000 / a.progresso.total.max(1)).cmp(&(b.progresso.concluidos * 1000 / b.progresso.total.max(1))))
            .then(a.cliente.cmp(&b.cliente))
    });
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn agora() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap().and_hms_opt(10, 0, 0).unwrap()
    }

    #[test]
    fn avaliacao_das_conferencias() {
        let mut m = Medidas::default();
        for (k, ..) in AUTOMATICAS {
            let v = avaliar(k, &m).unwrap();
            let esperado_ok = !matches!(k, "fechamento_gerado" | "fechamento_revisado" | "conciliacao");
            assert_eq!(v.ok, esperado_ok, "{k}: {}", v.detalhe);
        }
        m.sem_categoria = (3, 12_345);
        let v = avaliar("categorias", &m).unwrap();
        assert!(!v.ok);
        assert_eq!((v.qtd, v.centavos), (3, 12_345));
        assert!(v.detalhe.contains("R$ 123,45"), "{}", v.detalhe);
        m.sem_categoria = (1, 12_345);
        assert_eq!(avaliar("categorias", &m).unwrap().detalhe, "1 lançamento sem categoria, somando R$ 123,45");
        assert!(avaliar("conciliacao", &m).unwrap().detalhe.starts_with("sem extrato"));
        assert_eq!(situacao_do_item(Some("conciliacao"), "pendente", avaliar("conciliacao", &m).as_ref(), &m), "sem_extrato");
        m.nao_conciliados = Some((1, 1, 500));
        assert!(avaliar("conciliacao", &m).unwrap().detalhe.starts_with("1 de 1 movimento do extrato sem lançamento"));
        m.nao_conciliados = Some((0, 0, 0));
        assert!(!avaliar("conciliacao", &m).unwrap().ok, "extrato do mês não chegou");
        m.nao_conciliados = Some((10, 0, 0));
        assert!(avaliar("conciliacao", &m).unwrap().ok);
        // duas somas que podem ser o mesmo dinheiro: o resumo cita só o maior item
        m.nao_conciliados = Some((10, 2, 90_000));
        m.nao_conciliados_lados = (40_000, 50_000);
        m.achados = vec![("nota sem receita".into(), 70_000), ("receita sem nota".into(), 60_000)];
        let maior = |k: &str| avaliar(k, &m).unwrap().maior.map(|x| (x.titulo, x.centavos));
        {
            let b = Medidas { contabil: vec![("Pagamentos com conta bancária".into(), 89_000)], ..Default::default() };
            let v = avaliar("contabil", &b).unwrap();
            assert_eq!((v.link, v.maior.map(|x| x.link)), ("/ajustes", Some("/ajustes")), "pagamento sem conta se resolve em Ajustes");
        }
        assert_eq!(maior("conciliacao"), Some(("Saídas do extrato sem lançamento".into(), 50_000)));
        assert_eq!(maior("qualidade"), Some(("nota sem receita".into(), 70_000)));
        assert_eq!((maior("contabil"), maior("fontes")), (None, None));
        // casos que podem falar do mesmo dinheiro: o maior, nunca a soma
        m.achados = vec![("Receita caiu".into(), 50_000), ("Fonte parou".into(), 80_000)];
        let v = avaliar("qualidade", &m).unwrap();
        assert_eq!((v.qtd, v.centavos), (2, 80_000));
        assert!(v.detalhe.contains("R$ 500,00") && v.detalhe.contains("R$ 800,00"), "{}", v.detalhe);
        m.nao_conciliados = Some((10, 2, 30_000));
        m.nao_conciliados_lados = (20_000, 10_000);
        assert_eq!(avaliar("conciliacao", &m).unwrap().centavos, 20_000);
        m.fechamento = Some(("rascunho".into(), 2));
        assert!(!avaliar("fechamento_gerado", &m).unwrap().ok);
        m.fechamento = Some(("revisado".into(), 0));
        assert!(avaliar("fechamento_gerado", &m).unwrap().ok && avaliar("fechamento_revisado", &m).unwrap().ok);
        assert!(avaliar("inexistente", &m).is_none());
    }

    #[test]
    fn situacao_efetiva() {
        let ok = Verificacao { ok: true, qtd: 0, centavos: 0, detalhe: String::new(), link: "/", maior: None };
        let falha = Verificacao { ok: false, ..ok.clone() };
        assert_eq!(situacao("pendente", Some(&ok)), "feito");
        assert_eq!(situacao("pendente", Some(&falha)), "pendente");
        assert_eq!(situacao("feito", Some(&falha)), "ressalva");
        assert_eq!(situacao("nao_se_aplica", Some(&falha)), "nao_se_aplica");
        assert_eq!(situacao("feito", None), "feito");
        assert_eq!(situacao("pendente", None), "pendente");
    }

    async fn base() -> (SqlitePool, tempfile::TempDir, i64, i64) {
        let (pool, d) = crate::pipeline::testes::banco().await;
        let cofre = crate::cofre::Cofre::com_chave(&[3; 32]);
        let esc: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Escritório Teste') RETURNING id").fetch_one(&pool).await.unwrap();
        let c = crate::demo::carregar_demo(&pool, &cofre).await.unwrap()[0].id;
        sqlx::query("UPDATE clientes SET escritorio_id = ?").bind(esc).execute(&pool).await.unwrap();
        (pool, d, esc, c)
    }

    #[tokio::test]
    async fn checklist_do_mes_com_conferencias_e_decisoes() {
        let (pool, _d, esc, c) = base().await;
        let comp = "2026-11";
        let ch = obter(&pool, c, comp, agora()).await.unwrap();
        assert_eq!(ch.itens.len(), AUTOMATICAS.len() + MANUAIS_PADRAO.len());
        // prazo em dia útil de dezembro: 1º dia útil = 01/12/2026 (terça)
        let fontes = ch.itens.iter().find(|i| i.automatica.as_deref() == Some("fontes")).unwrap();
        assert_eq!(fontes.prazo, "2026-12-01");
        assert!(ch.itens.iter().any(|i| i.automatica.as_deref() == Some("fechamento_revisado") && i.situacao == "pendente"));
        assert_eq!(ch.progresso.total, ch.itens.len());
        // ler de novo não duplica
        assert_eq!(obter(&pool, c, comp, agora()).await.unwrap().itens.len(), ch.itens.len());

        // manual: feito e de volta
        let folha = ch.itens.iter().find(|i| i.automatica.is_none()).unwrap().id;
        alterar(&pool, c, folha, &Alteracao { status: Some("feito".into()), ..Default::default() }, "Sofia", agora()).await.unwrap();
        let ch2 = obter(&pool, c, comp, agora()).await.unwrap();
        let item = ch2.itens.iter().find(|i| i.id == folha).unwrap();
        assert_eq!((item.situacao, item.concluido_por.as_deref()), ("feito", Some("Sofia")));
        assert_eq!(ch2.progresso.concluidos, ch.progresso.concluidos + 1);
        alterar(&pool, c, folha, &Alteracao { status: Some("pendente".into()), ..Default::default() }, "Sofia", agora()).await.unwrap();
        assert_eq!(obter(&pool, c, comp, agora()).await.unwrap().itens.iter().find(|i| i.id == folha).unwrap().concluido_por, None);

        // automático que falha: feito exige nota (ressalva); não se aplica exige nota
        let rev = ch.itens.iter().find(|i| i.automatica.as_deref() == Some("fechamento_revisado")).unwrap().id;
        assert!(matches!(alterar(&pool, c, rev, &Alteracao { status: Some("feito".into()), ..Default::default() }, "Sofia", agora()).await, Err(ErroChecklist::Invalido(_))));
        assert!(matches!(alterar(&pool, c, rev, &Alteracao { status: Some("nao_se_aplica".into()), ..Default::default() }, "Sofia", agora()).await, Err(ErroChecklist::Invalido(_))));
        alterar(&pool, c, rev, &Alteracao { status: Some("feito".into()), nota: Some("cliente pediu para segurar o envio".into()), ..Default::default() }, "Sofia", agora()).await.unwrap();
        assert_eq!(obter(&pool, c, comp, agora()).await.unwrap().itens.iter().find(|i| i.id == rev).unwrap().situacao, "ressalva");

        // responsável só da equipe
        let u: i64 = sqlx::query_scalar("INSERT INTO usuarios (escritorio_id, nome, email, senha_hash, papel) VALUES (?, 'Marcos', 'marcos@exemplo.com', 'x', 'analista') RETURNING id")
            .bind(esc)
            .fetch_one(&pool)
            .await
            .unwrap();
        alterar(&pool, c, folha, &Alteracao { responsavel_id: Some(Some(u)), ..Default::default() }, "Sofia", agora()).await.unwrap();
        assert_eq!(obter(&pool, c, comp, agora()).await.unwrap().itens.iter().find(|i| i.id == folha).unwrap().responsavel.as_deref(), Some("Marcos"));
        assert!(alterar(&pool, c, folha, &Alteracao { responsavel_id: Some(Some(9999)), ..Default::default() }, "Sofia", agora()).await.is_err());

        // atraso: depois do prazo, o pendente fica atrasado
        let depois = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap().and_hms_opt(9, 0, 0).unwrap();
        // cliente cadastrado ontem: nada nasce atrasado
        sqlx::query("UPDATE clientes SET criado_em = '2026-12-14 08:00:00' WHERE id = ?").bind(c).execute(&pool).await.unwrap();
        assert_eq!(obter(&pool, c, comp, depois).await.unwrap().progresso.atrasados, 0);
        sqlx::query("UPDATE clientes SET criado_em = '2026-01-01 08:00:00' WHERE id = ?").bind(c).execute(&pool).await.unwrap();
        let tarde = obter(&pool, c, comp, depois).await.unwrap();
        assert!(tarde.progresso.atrasados > 0);
        assert!(tarde.itens.iter().filter(|i| i.atrasado).all(|i| i.situacao == "pendente"));

        // avulso: cria, aparece, apaga; item do modelo não se apaga
        let av = criar_avulso(&pool, c, comp, "Pedir contrato do empréstimo novo", None).await.unwrap();
        assert!(obter(&pool, c, comp, agora()).await.unwrap().itens.iter().any(|i| i.id == av && i.avulso));
        remover_avulso(&pool, c, av).await.unwrap();
        assert!(remover_avulso(&pool, c, folha).await.is_err());
    }

    /// Média 11 da P8: pendência de um mês não bloqueia a aprovação de outro.
    #[tokio::test]
    async fn conferencia_conta_so_o_mes() {
        let (pool, _d, _, c) = base().await;
        let fechado = crate::metricas::competencia_padrao(&pool, c).await.unwrap();
        let antes = crate::util::somar_meses(&fechado, -2).unwrap();
        // a mesma despesa em duas fontes, num mês antigo
        let (fonte, cat): (i64, i64) = sqlx::query_as("SELECT fonte_id, categoria_id FROM lancamentos WHERE cliente_id = ? AND tipo = 'despesa' AND categoria_id IS NOT NULL LIMIT 1").bind(c).fetch_one(&pool).await.unwrap();
        let outra: i64 = sqlx::query_scalar("INSERT INTO fontes (cliente_id, tipo, nome) VALUES (?, 'planilha', 'Outra planilha') RETURNING id").bind(c).fetch_one(&pool).await.unwrap();
        let lancar = |f: i64, dia: String, valor: f64, ch: &'static str| {
            sqlx::query("INSERT INTO lancamentos (cliente_id, fonte_id, id_externo, tipo, categoria_id, descricao, data_competencia, valor, status) VALUES (?, ?, ?, 'despesa', ?, 'Conta repetida', ?, ?, 'aberto')")
                .bind(c).bind(f).bind(ch).bind(cat).bind(dia).bind(valor).execute(&pool)
        };
        lancar(fonte, format!("{antes}-10"), 4_321.09, "p22-a").await.unwrap();
        lancar(outra, format!("{antes}-11"), 4_321.09, "p22-b").await.unwrap();
        // e um valor absurdo no último mês fechado, o único que a conferência por mês olha
        lancar(fonte, format!("{fechado}-10"), 9_000_000.0, "p22-c").await.unwrap();
        crate::conferencia::rodar(&pool, c).await.unwrap();

        let (velho, novo) = (medir(&pool, c, &antes, agora()).await.unwrap(), medir(&pool, c, &fechado, agora()).await.unwrap());
        assert_eq!(velho.duplicidades, (1, 432_109), "o par é deste mês");
        assert_eq!(novo.duplicidades, (0, 0), "o par é de outro mês");
        assert!(novo.achados.iter().any(|(t, _)| t.contains("fora do padrão")), "{:?}", novo.achados);
        assert!(!velho.achados.iter().any(|(t, _)| t.contains("fora do padrão")), "o achado é de outro mês: {:?}", velho.achados);
    }

    #[tokio::test]
    async fn modelo_do_escritorio_vale_para_os_meses() {
        let (pool, _d, esc, c) = base().await;
        let mut m = modelo(&pool, esc).await.unwrap();
        assert_eq!(m.len(), AUTOMATICAS.len() + MANUAIS_PADRAO.len());
        // desativa a conciliação, muda o prazo da folha, cria um item, tira um manual
        for i in m.iter_mut() {
            if i.automatica.as_deref() == Some("conciliacao") {
                i.ativo = false;
            }
            if i.titulo.starts_with("Conferir folha") {
                i.dia_util = 2;
            }
        }
        m.retain(|i| !i.titulo.starts_with("Registrar provisões"));
        m.push(ItemModelo { id: None, titulo: "Enviar relatório ao cliente".into(), descricao: None, automatica: None, dia_util: 6, ordem: 0, ativo: true });
        let salvo = salvar_modelo(&pool, esc, &m).await.unwrap();
        assert!(salvo.iter().any(|i| i.titulo == "Enviar relatório ao cliente"));
        assert!(!salvo.iter().any(|i| i.titulo.starts_with("Registrar provisões")));
        let ch = obter(&pool, c, "2026-11", agora()).await.unwrap();
        assert!(!ch.itens.iter().any(|i| i.automatica.as_deref() == Some("conciliacao")));
        assert_eq!(ch.itens.iter().find(|i| i.titulo.starts_with("Conferir folha")).unwrap().prazo, "2026-12-02");
        assert!(ch.itens.iter().any(|i| i.titulo == "Enviar relatório ao cliente"));
        // chave automática desconhecida é recusada
        let mut ruim = salvo.clone();
        ruim.push(ItemModelo { id: None, titulo: "x".into(), descricao: None, automatica: Some("inventada".into()), dia_util: 1, ordem: 0, ativo: true });
        assert!(salvar_modelo(&pool, esc, &ruim).await.is_err());
        // carteira: um resumo por cliente
        let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM clientes").fetch_all(&pool).await.unwrap();
        let cart = carteira(&pool, &ids, "2026-11", agora()).await.unwrap();
        assert_eq!(cart.len(), ids.len());
        assert!(cart.iter().all(|r| r.progresso.total > 0 && r.pendentes.len() == r.progresso.total - r.progresso.concluidos));
    }
    #[tokio::test]
    async fn adiamento_corrige_dezembro_sem_perder_o_que_a_pessoa_marcou() {
        let (pool, _d, _esc, c) = base().await;
        sqlx::query("UPDATE clientes SET regime_tributario = 'lucro_real' WHERE id = ?").bind(c).execute(&pool).await.unwrap();
        // como o código anterior deixava: um item marcado, um anotado, um intocado, e um avulso da pessoa
        for (chave, titulo, status, nota, por) in [
            (Some("ultimo_pis_cofins"), "Apurar o último PIS/Cofins (dezembro de 2026)", "pendente", None, None),
            (Some("saldo_credor"), "Levantar o saldo credor de PIS/Cofins em 31/12/2026", "pendente", Some("pedir a EFD ao cliente"), None),
            (Some("retencao_servicos"), "Tirar PIS e Cofins da retenção nas notas de serviço de 2027", "feito", None, Some("Sofia")),
            (None, "Ligar para o cliente", "pendente", None, None),
        ] {
            sqlx::query("INSERT INTO checklist_itens (cliente_id, competencia, titulo, descricao, prazo, transicao, status, nota, concluido_por) VALUES (?, '2026-12', ?, 'Dezembro é o último mês', '2027-01-04', ?, ?, ?, ?)")
                .bind(c)
                .bind(titulo)
                .bind(chave)
                .bind(status)
                .bind(nota)
                .bind(por)
                .execute(&pool)
                .await
                .unwrap();
        }
        sqlx::raw_sql(include_str!("../migrations/0056_transicao_adiada.sql")).execute(&pool).await.unwrap();

        let ch = obter(&pool, c, "2026-12", agora()).await.unwrap();
        let item = |k: &str| ch.itens.iter().find(|i| i.transicao.as_deref() == Some(k));
        assert!(item("ultimo_pis_cofins").is_none(), "intocado sai");
        let saldo = item("saldo_credor").unwrap();
        assert_eq!((saldo.status.as_str(), saldo.nota.as_deref(), saldo.prazo.as_str()), ("pendente", Some("pedir a EFD ao cliente"), "2027-03-04"));
        let ret = item("retencao_servicos").unwrap();
        assert_eq!((ret.situacao, ret.concluido_por.as_deref(), ret.prazo.as_str()), ("feito", Some("Sofia"), "2027-01-04"));
        for i in [saldo, ret] {
            let d = i.descricao.as_deref().unwrap();
            assert!(i.titulo.starts_with("Data mudou") && d.contains("28/02/2027") && d.contains("ainda pode mudar") && !d.contains("último mês"), "{i:?}");
            assert!(i.estimativa.is_none());
        }
        assert!(ch.itens.iter().any(|i| i.titulo == "Ligar para o cliente" && i.avulso));
        // os itens certos nascem no fechamento de fevereiro
        let fev = obter(&pool, c, "2027-02", agora()).await.unwrap();
        assert_eq!(fev.itens.iter().find(|i| i.transicao.as_deref() == Some("ultimo_pis_cofins")).unwrap().prazo, "2027-03-04");
        assert_eq!(fev.itens.iter().find(|i| i.transicao.as_deref() == Some("primeira_cbs")).unwrap().prazo, "2027-03-01");
    }
}
