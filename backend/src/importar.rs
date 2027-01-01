//! Importação de planilha de QUALQUER formato, em duas fases.
//!
//! LEITURA (gera uma prévia, nada entra na base):
//! 1. o motor lê o arquivo (todas as abas) e o original fica guardado;
//! 2. a estrutura é reconhecida pela memória do escritório; se for nova, a
//!    IA olha uma amostra e devolve o mapeamento (sem IA: regras);
//! 3. o MOTOR aplica o mapeamento a todas as linhas (descartes explicados);
//! 4. contas: memória (correção do contador primeiro) > IA > regras, com
//!    travas de código no que a IA devolve;
//! 5. o motor monta um livro por empresa e confere a soma ao centavo.
//!
//! GRAVAÇÃO (depois que o contador revisa empresas, destinos e contas):
//! 6. cada empresa vai para o cliente escolhido (ou um novo) pelo pipeline
//!    de sempre (bruto → padronizado → SQL), com origem rastreável;
//! 7. o fechamento do último mês fechado é gerado.
//!
//! Cada etapa é gravada em `importacoes` enquanto acontece.

use std::collections::HashMap;

use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use dados::fontes::Entrada;
use dados::fontes::planilha_lida::Pacote;
use dados::armazem::ErroArmazem;
use dados::memoria_leitura;
use dados::pipeline;
use dados::util::normalizar_texto;
use motor::classificar::{classificar, grupo_valido, tipo_do_grupo};
use motor::planilha::{self, Classe, Leitura, Montagem};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::acesso::Usuario;
use crate::api::{AppEstado, ErroApi};
use crate::ia;
use crate::ia::planilha::EmpresaSugerida;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Etapa {
    pub etapa: String,
    /// "ia" | "regras" | "memoria" | "motor" | "aviso"
    pub por: String,
    pub detalhe: String,
}

/// Etapas de uma importação, gravadas no banco enquanto acontecem.
pub struct Progresso {
    pool: SqlitePool,
    id: i64,
    pub etapas: Vec<Etapa>,
}

impl Progresso {
    pub async fn etapa(&mut self, nome: &str, por: &str, detalhe: impl Into<String>) {
        self.etapas.push(Etapa { etapa: nome.into(), por: por.into(), detalhe: detalhe.into() });
        let r = sqlx::query("UPDATE importacoes SET etapas = ?, atualizada_em = datetime('now') WHERE id = ?")
            .bind(serde_json::to_string(&self.etapas).unwrap_or_default())
            .bind(self.id)
            .execute(&self.pool)
            .await;
        if let Err(e) = r {
            tracing::warn!("importação {}: não foi possível gravar a etapa: {e}", self.id);
        }
    }
}

// ---------- prévia ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Destino {
    pub cliente_id: i64,
    pub nome: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmpresaPrevia {
    pub nome: String,
    pub lancamentos: usize,
    pub entradas: f64,
    pub saidas: f64,
    pub confere: bool,
    /// Primeiro e último mês com lançamentos.
    pub de: Option<String>,
    pub ate: Option<String>,
    pub sugestao: Option<EmpresaSugerida>,
    /// Cliente existente sugerido (mesmo nome, ou o pedido). `None` = cliente novo.
    pub destino: Option<Destino>,
    /// O título ou o nome do arquivo traz outro cliente do escritório, não o que estava aberto:
    /// o destino sugerido passa a ser esse outro, com aviso em destaque.
    #[serde(default)]
    pub outro_cliente: Option<OutroCliente>,
    /// O que este arquivo faz com o que já está no destino: novas, já estavam, mudaram de valor.
    #[serde(default)]
    pub comparacao: Option<Comparacao>,
    /// Meses do arquivo que o destino já tem aprovados (o número aprovado só muda reabrindo).
    #[serde(default)]
    pub meses_aprovados: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutroCliente {
    pub cliente_id: i64,
    pub nome: String,
    /// O cliente que estava aberto quando o arquivo foi enviado.
    pub aberto: String,
    /// "título da planilha" | "nome do arquivo"
    pub onde: String,
    /// "nome" | "CNPJ"
    pub pelo: String,
}

/// Uma linha que já estava na base com outro valor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mudanca {
    pub data: String,
    pub descricao: String,
    pub antes: f64,
    pub depois: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Comparacao {
    /// Linhas que não estavam na base.
    pub novas: usize,
    /// Linhas iguais às que já estavam (não mudam nada).
    pub iguais: usize,
    /// Linhas que já estavam com outro valor (a mesma data, tipo e descrição).
    pub mudaram: usize,
    /// Já gravadas nos meses deste arquivo e que não estão mais nele: saem ao gravar.
    pub saem: usize,
    /// Até 5 das que mudaram, antes → depois.
    pub lista: Vec<Mudanca>,
}

/// Compara as linhas do arquivo com o que a mesma fonte (cliente + estrutura) já tem na base, pelo mesmo id
/// de conteúdo que a gravação usa. Linha que sumiu e linha nova com a mesma data, tipo e descrição = valor mudou.
pub async fn comparar(pool: &SqlitePool, cliente_id: i64, impressao: &str, lancamentos: &[motor::livro::Lancamento]) -> Result<Comparacao, sqlx::Error> {
    let fonte: Option<i64> = sqlx::query_scalar("SELECT id FROM fontes WHERE cliente_id = ? AND tipo = 'planilha_lida' AND chave_estrutura = ? ORDER BY id LIMIT 1")
        .bind(cliente_id)
        .bind(impressao)
        .fetch_optional(pool)
        .await?;
    let existentes: Vec<(String, String, String, Option<String>, f64)> = match fonte {
        Some(f) => sqlx::query_as("SELECT id_externo, data_competencia, tipo, descricao, valor FROM lancamentos WHERE fonte_id = ?").bind(f).fetch_all(pool).await?,
        None => vec![],
    };
    let pacote = Pacote { arquivo: String::new(), lancamentos: lancamentos.to_vec(), grupos: Default::default(), grupos_do_tipo: Default::default(), arquivo_id: None, leitura: None };
    let registros = dados::fontes::planilha_lida::registros(&pacote).registros;
    let ids: std::collections::HashSet<&str> = registros.iter().map(|r| r.id_externo.as_str()).collect();
    let ja: std::collections::HashSet<&str> = existentes.iter().map(|x| x.0.as_str()).collect();
    let comps: std::collections::HashSet<String> = lancamentos.iter().map(|l| l.data_competencia.chars().take(7).collect()).collect();
    let mut saem: Vec<&(String, String, String, Option<String>, f64)> =
        existentes.iter().filter(|x| comps.contains(&x.1.chars().take(7).collect::<String>()) && !ids.contains(x.0.as_str())).collect();
    let desc = |d: &Option<String>| d.as_deref().map(normalizar_texto).unwrap_or_default();
    let mut c = Comparacao::default();
    for (r, l) in registros.iter().zip(lancamentos) {
        if ja.contains(r.id_externo.as_str()) {
            c.iguais += 1;
        } else if let Some(i) = saem.iter().position(|x| x.1 == l.data_competencia && x.2 == l.tipo && desc(&x.3) == desc(&l.descricao)) {
            let x = saem.remove(i);
            c.mudaram += 1;
            if c.lista.len() < 5 {
                let descricao = l.descricao.clone().or_else(|| l.categoria.clone()).unwrap_or_else(|| "sem descrição".into());
                c.lista.push(Mudanca { data: l.data_competencia.clone(), descricao, antes: x.4, depois: l.centavos as f64 / 100.0 });
            }
        } else {
            c.novas += 1;
        }
    }
    c.saem = saem.len();
    Ok(c)
}

/// Meses que o cliente já tem aprovados, entre os pedidos.
async fn meses_aprovados(pool: &SqlitePool, cliente_id: i64, comps: &[String]) -> Result<Vec<String>, sqlx::Error> {
    let aprovados: Vec<String> = sqlx::query_scalar("SELECT competencia FROM fechamentos WHERE cliente_id = ? AND status = 'revisado' ORDER BY competencia").bind(cliente_id).fetch_all(pool).await?;
    Ok(aprovados.into_iter().filter(|c| comps.contains(c)).collect())
}

/// Palavras do nome que identificam a empresa (sem "Ltda", "ME" e afins).
fn nucleo_do_nome(nome: &str) -> String {
    const SUFIXOS: [&str; 10] = ["ltda", "limitada", "me", "epp", "eireli", "mei", "sa", "s", "a", "cia"];
    normalizar_texto(nome).split(' ').filter(|p| !SUFIXOS.contains(p)).collect::<Vec<_>>().join(" ")
}

/// O título da planilha ou o nome do arquivo traz o nome (ou o CNPJ) de OUTRO cliente do escritório, e não o
/// do cliente aberto? `textos`: (onde, texto).
fn achar_outro_cliente(textos: &[(&str, String)], clientes: &[(i64, String, Option<String>)], aberto: i64) -> Option<OutroCliente> {
    let nome_aberto = clientes.iter().find(|c| c.0 == aberto).map(|c| c.1.clone())?;
    let palavras: Vec<(&str, String, String)> =
        textos.iter().map(|(onde, t)| (*onde, format!(" {} ", normalizar_texto(t)), t.chars().filter(|c| c.is_ascii_digit()).collect::<String>())).collect();
    let tem_nome = |nome: &str| {
        let n = nucleo_do_nome(nome);
        (n.len() >= 5).then(|| palavras.iter().find(|(_, t, _)| t.contains(&format!(" {n} "))).map(|x| x.0)).flatten()
    };
    let tem_cnpj = |cnpj: &Option<String>| {
        let d: String = cnpj.as_deref().unwrap_or_default().chars().filter(|c| c.is_ascii_digit()).collect();
        (d.len() == 14).then(|| palavras.iter().find(|(_, _, ds)| ds.contains(&d)).map(|x| x.0)).flatten()
    };
    let aberto_cnpj = clientes.iter().find(|c| c.0 == aberto).and_then(|c| c.2.clone());
    if tem_nome(&nome_aberto).is_some() || tem_cnpj(&aberto_cnpj).is_some() {
        return None;
    }
    clientes.iter().filter(|c| c.0 != aberto).find_map(|(id, nome, cnpj)| {
        let (onde, pelo) = match (tem_nome(nome), tem_cnpj(cnpj)) {
            (Some(o), _) => (o, "nome"),
            (None, Some(o)) => (o, "CNPJ"),
            _ => return None,
        };
        Some(OutroCliente { cliente_id: *id, nome: nome.clone(), aberto: nome_aberto.clone(), onde: onde.into(), pelo: pelo.into() })
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContaPrevia {
    pub chave: String,
    pub rotulo: String,
    pub exemplos: Vec<String>,
    pub qtd: i64,
    pub total: f64,
    pub tipo: String,
    pub categoria: String,
    pub grupo: String,
    /// "contador" | "memoria" | "ia" | "regras"
    pub origem: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Previa {
    pub arquivo: String,
    pub arquivo_id: i64,
    pub impressao: String,
    pub leitura_id: Option<i64>,
    pub leitura_por: String,
    pub classificacao_por: String,
    pub observacoes: Vec<String>,
    pub mapeamento: planilha::Mapeamento,
    pub descartes: Vec<planilha::Descarte>,
    pub empresas: Vec<EmpresaPrevia>,
    pub contas: Vec<ContaPrevia>,
    /// Classes decididas na leitura (memória/IA), reaplicadas ao gravar.
    pub classes: HashMap<String, Classe>,
    pub empresas_ia: Vec<EmpresaSugerida>,
    /// Sinais de leitura errada que o motor ainda vê depois da autocorreção.
    #[serde(default)]
    pub suspeitas: Vec<planilha::Suspeita>,
    /// Perguntas da IA ao contador; a resposta troca o mapeamento e a planilha é relida.
    #[serde(default)]
    pub duvidas: Vec<ia::planilha::Duvida>,
}

/// Aplica o mapeamento; vazio ou com erro conta como falha.
fn aplicar(arq: &planilha::Arquivo, m: &planilha::Mapeamento) -> Result<Leitura, String> {
    let l = planilha::aplicar(arq, m)?;
    if l.linhas.is_empty() {
        return Err("nenhuma linha virou lançamento".into());
    }
    Ok(l)
}

/// Mapeamento lembrado, com a empresa do arquivo inteiro vinda do título ou
/// do nome DESTE arquivo (não do arquivo que originou a leitura), e a primeira
/// linha de cada tabela conferida pela posição do cabeçalho DESTE arquivo.
fn mapeamento_lembrado(v: &Value, regras: &planilha::Mapeamento, arq: &planilha::Arquivo) -> Option<(planilha::Mapeamento, Vec<String>)> {
    let mut m: planilha::Mapeamento = serde_json::from_value(v.clone()).ok()?;
    if m.empresa.is_some() {
        m.empresa = regras.empresa.clone();
    }
    let acertos = planilha::acertar_cabecalho(arq, &mut m);
    Some((m, acertos))
}

/// Monta um livro por empresa e aplica as correções do contador (por nome de conta).
fn montar(leitura: &Leitura, classes: &HashMap<String, Classe>, do_contador: &HashMap<String, String>) -> (Vec<Montagem>, usize) {
    let mut montagens = planilha::montar(leitura, classes, 1);
    let mut corrigidas = 0;
    for m in montagens.iter_mut() {
        let tipos: HashMap<String, String> = m.livro.lancamentos.iter().filter_map(|l| l.categoria.clone().map(|c| (c, l.tipo.clone()))).collect();
        for (cat, grupo) in m.livro.grupos.iter_mut() {
            if let Some(g) = do_contador.get(&normalizar_texto(cat))
                && g != grupo
                && tipo_do_grupo(g).is_none_or(|t| tipos.get(cat).is_some_and(|x| x == t))
            {
                *grupo = g.clone();
                corrigidas += 1;
            }
        }
    }
    (montagens, corrigidas)
}

async fn cliente_do_escritorio(pool: &SqlitePool, escritorio_id: i64, cliente_id: i64) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT nome FROM clientes WHERE id = ? AND escritorio_id = ?").bind(cliente_id).bind(escritorio_id).fetch_optional(pool).await
}

/// Fase 1: lê e classifica. Nada entra na base (só o arquivo original e a memória da leitura).
pub async fn ler(e: &AppEstado, escritorio_id: i64, cliente_pedido: Option<i64>, arquivo_id: i64, nome: &str, bytes: &[u8], prog: &mut Progresso) -> Result<Previa, ErroApi> {
    let arq = planilha::ler(nome, bytes).map_err(ErroApi::requisicao)?;
    let linhas: usize = arq.abas.iter().map(|a| a.linhas.len()).sum();
    prog.etapa("ler", "motor", format!("{}, {}; original guardado", dados::util::qtd(arq.abas.len(), "aba", "abas"), dados::util::qtd(linhas, "linha", "linhas"))).await;
    let uso = ia::planilha::Uso { pool: &e.pool, cliente: cliente_pedido, escritorio: Some(escritorio_id), importacao: Some(prog.id) };
    let impressao = planilha::impressao(&arq);
    let regras = planilha::sugerir(&arq);
    let mut observacoes = Vec::new();

    // estrutura: memória > IA > regras
    let mut empresas_ia: Vec<EmpresaSugerida> = Vec::new();
    let mut leitura_por = "regras";
    let memoria = memoria_leitura::buscar_leitura(&e.pool, escritorio_id, &impressao).await?;
    // leitura feita só por regras não impede de pedir à IA, se ela estiver disponível
    let lembrada = memoria.filter(|m| m.origem != "regras" || e.ia.is_none());
    let mut leitura_id = None;
    let mut duvidas: Vec<ia::planilha::Duvida> = Vec::new();
    let falha_regras = |err: String| ErroApi::requisicao(format!("não consegui ler a planilha: {err}"));
    let (mapeamento, leitura) = if let Some(m) = &lembrada
        && let Some((map, acertos)) = mapeamento_lembrado(&m.mapeamento, &regras, &arq)
        && let Ok(l) = aplicar(&arq, &map)
    {
        leitura_por = "memoria";
        leitura_id = Some(m.id);
        empresas_ia = serde_json::from_value(m.empresas.clone()).unwrap_or_default();
        memoria_leitura::marcar_uso(&e.pool, m.id).await?;
        let como = match m.origem.as_str() {
            "ia" => "pela IA",
            "contador" => "confirmada pelo contador",
            outra => outra,
        };
        prog.etapa(
            "entender a estrutura",
            "memoria",
            format!("estrutura já conhecida (lida antes em \"{}\", {como}); o motor aplicou a mesma leitura, sem chamar a IA", m.exemplo.clone().unwrap_or_default()),
        )
        .await;
        for a in acertos {
            prog.etapa("conferir o cabeçalho", "motor", a).await;
        }
        (map, l)
    } else if let Some(ia) = &e.ia {
        prog.etapa("entender a estrutura", "ia", "estrutura nova: a IA está olhando uma amostra…").await;
        let amostra = planilha::amostra(&arq, 45);
        match ia::planilha::mapear(uso, ia, nome, &amostra, &regras).await {
            Ok(prop) => {
                // mesmo um mapeamento que não gerou nada passa pela autocorreção
                match planilha::aplicar(&arq, &prop.mapeamento) {
                    Ok(primeira) => {
                        let mut obs = prop.observacoes;
                        let mut duv = prop.duvidas;
                        prog.etapa("entender a estrutura", "ia", dados::util::qtd(prop.mapeamento.tabelas.len(), "tabela mapeada", "tabelas mapeadas")).await;
                        let (m, l) = autocorrigir(uso, ia, &arq, nome, &amostra, prop.mapeamento, primeira, &mut obs, &mut duv, prog).await;
                        if l.linhas.is_empty() {
                            prog.etapa("entender a estrutura", "aviso", "o mapeamento da IA não gerou lançamentos; usei as regras").await;
                            let l = aplicar(&arq, &regras).map_err(falha_regras)?;
                            (regras, l)
                        } else {
                            leitura_por = "ia";
                            empresas_ia = prop.empresas;
                            observacoes = obs;
                            duvidas = duv;
                            (m, l)
                        }
                    }
                    Err(err) => {
                        prog.etapa("entender a estrutura", "aviso", format!("o mapeamento da IA não funcionou ({err}); usei as regras")).await;
                        let l = aplicar(&arq, &regras).map_err(falha_regras)?;
                        (regras, l)
                    }
                }
            }
            Err(err) => {
                prog.etapa("entender a estrutura", "aviso", format!("{err}; usei as regras")).await;
                let l = aplicar(&arq, &regras).map_err(falha_regras)?;
                (regras, l)
            }
        }
    } else {
        let l = aplicar(&arq, &regras).map_err(falha_regras)?;
        prog.etapa("entender a estrutura", "regras", "IA não configurada no servidor; leitura por palavras-chave").await;
        (regras, l)
    };
    let mut suspeitas = planilha::diagnosticar(&mapeamento, &leitura);
    // linha com cara de lançamento antes da primeira linha lida não some calada
    suspeitas.extend(planilha::linhas_puladas(&arq, &mapeamento));
    if !suspeitas.is_empty() {
        prog.etapa("conferir a leitura", "aviso", format!("{} para conferir: {}", dados::util::qtd(suspeitas.len(), "ponto", "pontos"), suspeitas[0].mensagem)).await;
    }
    if !duvidas.is_empty() {
        prog.etapa("dúvidas", "ia", format!("{} para você confirmar antes de gravar", dados::util::qtd(duvidas.len(), "pergunta", "perguntas"))).await;
    }
    if leitura_por != "memoria" {
        let empresas_json = serde_json::to_value(&empresas_ia).unwrap_or_default();
        let mapa_json = serde_json::to_value(&mapeamento).unwrap_or_default();
        leitura_id = Some(memoria_leitura::lembrar_leitura(&e.pool, escritorio_id, &impressao, &mapa_json, &empresas_json, leitura_por, nome).await?);
    }
    prog.etapa(
        "aplicar a todas as linhas",
        "motor",
        format!("{} de {}; {} com motivo", dados::util::qtd(leitura.linhas.len(), "lançamento", "lançamentos"), dados::util::qtd(leitura.percorridas, "linha percorrida", "linhas percorridas"), dados::util::qtd(leitura.descartes.len(), "descartada", "descartadas")),
    )
    .await;

    // contas: memória (correção do contador primeiro) > IA > regras
    let chaves: Vec<String> = leitura.chaves.iter().map(|c| c.chave.clone()).collect();
    let mut origem: HashMap<String, &'static str> = HashMap::new();
    let mut classes: HashMap<String, Classe> = HashMap::new();
    for (k, c) in memoria_leitura::classes(&e.pool, escritorio_id, &chaves).await? {
        if grupo_valido(&c.grupo) && (c.tipo == "receita" || c.tipo == "despesa") {
            origem.insert(k.clone(), if c.origem == "contador" { "contador" } else { "memoria" });
            classes.insert(k, Classe { categoria: c.categoria, grupo: c.grupo, tipo: c.tipo });
        }
    }
    let da_memoria = classes.len();
    let faltam: Vec<planilha::Chave> = leitura.chaves.iter().filter(|c| !classes.contains_key(&c.chave)).cloned().collect();
    let mut pela_ia = 0;
    let mut classificacao_por = if da_memoria > 0 { "memoria" } else { "regras" };
    if !faltam.is_empty()
        && let Some(ia) = &e.ia
    {
        prog.etapa("classificar as contas", "ia", format!("{}: a IA está classificando…", dados::util::qtd(faltam.len(), "conta nova", "contas novas"))).await;
        let atividade = empresas_ia.iter().filter_map(|x| x.atividade.clone()).collect::<Vec<_>>().join(", ");
        match ia::planilha::classificar_contas(uso, ia, &atividade, &faltam).await {
            Ok(c) => {
                let conflitos = faltam
                    .iter()
                    .filter(|k| matches!(k.tipo.as_deref(), Some(t @ ("receita" | "despesa")) if c.get(&k.chave).is_some_and(|x| x.tipo != t)))
                    .count();
                if conflitos > 0 {
                    prog.etapa("classificar as contas", "aviso", format!("{} com tipo da planilha diferente do grupo; vale o tipo da planilha, confira abaixo", dados::util::qtd(conflitos, "conta", "contas"))).await;
                }
                let novas: Vec<(String, Option<String>, String, String)> = c.iter().map(|(k, x)| (k.clone(), x.categoria.clone(), x.grupo.clone(), x.tipo.clone())).collect();
                memoria_leitura::lembrar_classes(&e.pool, escritorio_id, &novas).await?;
                pela_ia = c.len();
                classificacao_por = "ia";
                for k in c.keys() {
                    origem.insert(k.clone(), "ia");
                }
                classes.extend(c);
            }
            Err(err) => prog.etapa("classificar as contas", "aviso", format!("{err}; usei as regras")).await,
        }
    }
    let pelas_regras = leitura.chaves.len() - classes.len();
    let mut partes = Vec::new();
    if da_memoria > 0 {
        partes.push(dados::util::qtd(da_memoria, "já conhecida", "já conhecidas"));
    }
    if pela_ia > 0 {
        partes.push(format!("{pela_ia} pela IA"));
    }
    if pelas_regras > 0 {
        partes.push(format!("{pelas_regras} pelas palavras-chave"));
    }
    prog.etapa("classificar as contas", classificacao_por, format!("{}: {}", dados::util::qtd(leitura.chaves.len(), "conta", "contas"), partes.join(", "))).await;

    // livros por empresa, conferidos
    let do_contador = memoria_leitura::grupos_do_contador(&e.pool, escritorio_id).await?;
    let (montagens, corrigidas) = montar(&leitura, &classes, &do_contador);
    if corrigidas > 0 {
        prog.etapa("classificar as contas", "memoria", format!("{} a correção que o contador já fez no plano de contas", dados::util::qtd(corrigidas, "conta segue", "contas seguem"))).await;
    }
    let todas = montagens.iter().all(|m| m.conferencia["confere"] == json!(true));
    prog.etapa("conferir", "motor", if todas { "soma lida = soma montada, ao centavo, em todas as empresas" } else { "ATENÇÃO: alguma soma não conferiu" }).await;

    // contas para a revisão
    let contas = leitura
        .chaves
        .iter()
        .map(|k| {
            let (mut categoria, mut grupo, tipo, mut org) = match classes.get(&k.chave) {
                Some(c) => (c.categoria.clone().unwrap_or_else(|| k.rotulo.clone()), c.grupo.clone(), c.tipo.clone(), origem.get(&k.chave).copied().unwrap_or("memoria")),
                None => {
                    let tipo = k.tipo.clone().filter(|t| t == "receita" || t == "despesa").unwrap_or_else(|| planilha::tipo_pela_regra(&k.chave).to_string());
                    (k.rotulo.clone(), classificar(&k.rotulo, &tipo).to_string(), tipo, "regras")
                }
            };
            if let Some(g) = do_contador.get(&normalizar_texto(&categoria))
                && tipo_do_grupo(g).is_none_or(|t| t == tipo)
            {
                grupo = g.clone();
                org = "contador";
            }
            categoria.truncate(80);
            ContaPrevia { chave: k.chave.clone(), rotulo: k.rotulo.clone(), exemplos: k.exemplos.clone(), qtd: k.qtd, total: k.total, tipo, categoria, grupo, origem: org.into() }
        })
        .collect();

    // empresas e destino sugerido
    let uma_so = montagens.len() == 1;
    let existentes: Vec<(i64, String, Option<String>)> = sqlx::query_as("SELECT id, nome, cnpj FROM clientes WHERE escritorio_id = ?").bind(escritorio_id).fetch_all(&e.pool).await?;
    // o título: as primeiras linhas da primeira aba com dados
    let titulo: String = arq.abas.iter().find(|a| a.linhas.len() >= 2).map(|a| a.linhas.iter().take(3).flatten().cloned().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let mut empresas = Vec::new();
    for m in &montagens {
        let mut outro_cliente = None;
        let destino = match cliente_pedido.filter(|_| uma_so) {
            Some(c) => {
                outro_cliente = achar_outro_cliente(&[("nome do arquivo", nome.to_string()), ("título da planilha", format!("{titulo} {}", m.empresa))], &existentes, c);
                match &outro_cliente {
                    Some(o) => {
                        prog.etapa("conferir o cliente", "aviso", format!("o {} traz o {} de {}, não de {}: o destino sugerido é {}", o.onde, o.pelo, o.nome, o.aberto, o.nome)).await;
                        Some(Destino { cliente_id: o.cliente_id, nome: o.nome.clone() })
                    }
                    None => cliente_do_escritorio(&e.pool, escritorio_id, c).await?.map(|nome| Destino { cliente_id: c, nome }),
                }
            }
            None => existentes.iter().find(|(_, n, _)| normalizar_texto(n) == normalizar_texto(&m.empresa)).map(|(id, n, _)| Destino { cliente_id: *id, nome: n.clone() }),
        };
        let comps = m.livro.competencias();
        let (comparacao, aprovados) = match &destino {
            Some(d) => (Some(comparar(&e.pool, d.cliente_id, &impressao, &m.livro.lancamentos).await?), meses_aprovados(&e.pool, d.cliente_id, &comps).await?),
            None => (None, vec![]),
        };
        empresas.push(EmpresaPrevia {
            nome: m.empresa.clone(),
            lancamentos: m.livro.lancamentos.len(),
            entradas: m.conferencia["entradas"].as_f64().unwrap_or(0.0),
            saidas: m.conferencia["saidas"].as_f64().unwrap_or(0.0),
            confere: m.conferencia["confere"] == json!(true),
            de: comps.first().cloned(),
            ate: comps.last().cloned(),
            sugestao: empresas_ia.iter().find(|x| normalizar_texto(&x.nome) == normalizar_texto(&m.empresa)).cloned(),
            destino,
            outro_cliente,
            comparacao,
            meses_aprovados: aprovados,
        });
    }
    prog.etapa("prévia pronta", "motor", format!("{} e {} para revisar antes de gravar", dados::util::qtd(empresas.len(), "empresa", "empresas"), dados::util::qtd(leitura.chaves.len(), "conta", "contas"))).await;

    Ok(Previa {
        arquivo: nome.to_string(),
        arquivo_id,
        impressao,
        leitura_id,
        leitura_por: leitura_por.into(),
        classificacao_por: classificacao_por.into(),
        observacoes,
        mapeamento,
        descartes: leitura.descartes,
        empresas,
        contas,
        classes,
        empresas_ia,
        suspeitas,
        duvidas,
    })
}

/// Até 2 rodadas: o motor diagnostica a leitura; se houver sinal de erro, a IA
/// corrige o mapeamento e o motor reaplica. Só fica a correção que melhora o diagnóstico.
#[allow(clippy::too_many_arguments)]
async fn autocorrigir(
    uso: ia::planilha::Uso<'_>,
    ia: &crate::ia::Ia,
    arq: &planilha::Arquivo,
    nome: &str,
    amostra: &str,
    mut mapeamento: planilha::Mapeamento,
    mut leitura: Leitura,
    observacoes: &mut Vec<String>,
    duvidas: &mut Vec<ia::planilha::Duvida>,
    prog: &mut Progresso,
) -> (planilha::Mapeamento, Leitura) {
    let mut suspeitas = planilha::diagnosticar(&mapeamento, &leitura);
    for rodada in 1..=2 {
        let antes = planilha::gravidade(&suspeitas);
        if antes == 0 {
            break;
        }
        prog.etapa("corrigir a leitura", "ia", format!("o motor achou {} de leitura errada ({}); a IA está revendo o mapeamento (rodada {rodada})…", dados::util::qtd(suspeitas.len(), "sinal", "sinais"), suspeitas[0].mensagem)).await;
        let prop = match ia::planilha::corrigir(uso, ia, nome, amostra, &mapeamento, &suspeitas, leitura.linhas.len()).await {
            Ok(p) => p,
            Err(err) => {
                prog.etapa("corrigir a leitura", "aviso", format!("{err}; fica a primeira leitura")).await;
                break;
            }
        };
        let Ok(nova) = aplicar(arq, &prop.mapeamento) else {
            prog.etapa("corrigir a leitura", "aviso", "a correção não gerou lançamentos; fica a leitura anterior").await;
            break;
        };
        let novas = planilha::diagnosticar(&prop.mapeamento, &nova);
        let depois = planilha::gravidade(&novas);
        if depois >= antes {
            prog.etapa("corrigir a leitura", "aviso", "a correção não melhorou a conferência; fica a leitura anterior").await;
            break;
        }
        prog.etapa("corrigir a leitura", "ia", format!("corrigido: {} → {}; sinais de erro {} → {}", leitura.linhas.len(), dados::util::qtd(nova.linhas.len(), "lançamento", "lançamentos"), suspeitas.len(), novas.len())).await;
        observacoes.extend(prop.observacoes);
        if !prop.duvidas.is_empty() {
            *duvidas = prop.duvidas;
        } else {
            // dúvidas antigas só valem se ainda se aplicam ao mapeamento novo
            *duvidas = ia::planilha::validar_duvidas(&prop.mapeamento, std::mem::take(duvidas));
        }
        mapeamento = prop.mapeamento;
        leitura = nova;
        suspeitas = novas;
    }
    (mapeamento, leitura)
}

// ---------- gravação ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DestinoEmpresa {
    /// Nome da empresa como aparece na prévia.
    pub nome: String,
    /// Cliente existente.
    #[serde(default)]
    pub cliente_id: Option<i64>,
    /// Criar um cliente com este nome.
    #[serde(default)]
    pub novo_nome: Option<String>,
    /// Não gravar esta empresa.
    #[serde(default)]
    pub ignorar: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContaAjustada {
    pub chave: String,
    pub grupo: String,
    #[serde(default)]
    pub categoria: Option<String>,
}

fn sim() -> bool {
    true
}

/// O que o contador decidiu na revisão. Vazio = aceitar a prévia como está.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decisao {
    #[serde(default)]
    pub empresas: Vec<DestinoEmpresa>,
    #[serde(default)]
    pub contas: Vec<ContaAjustada>,
    #[serde(default = "sim")]
    pub fechamento: bool,
}

impl Default for Decisao {
    fn default() -> Self {
        Decisao { empresas: vec![], contas: vec![], fechamento: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmpresaImportada {
    pub cliente_id: i64,
    pub nome: String,
    pub cliente_novo: bool,
    pub conferencia: Value,
    pub ingestao: pipeline::Ingestao,
    pub fechamento: Option<Value>,
    /// Pares suspeitos de duplicidade com OUTRAS fontes, a decidir.
    pub duplicidades: i64,
    /// Novas, já estavam e mudaram de valor, contadas antes de gravar.
    #[serde(default)]
    pub comparacao: Option<Comparacao>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Importacao {
    pub arquivo: String,
    /// Arquivo original guardado (para reler).
    pub arquivo_id: i64,
    /// Leitura usada (memória do escritório).
    pub leitura_id: Option<i64>,
    pub leitura_por: String,
    pub classificacao_por: String,
    pub etapas: Vec<Etapa>,
    pub observacoes: Vec<String>,
    pub mapeamento: planilha::Mapeamento,
    pub descartes: Vec<planilha::Descarte>,
    pub empresas: Vec<EmpresaImportada>,
    /// Empresas da planilha que o contador decidiu não gravar.
    pub ignoradas: Vec<String>,
}

/// Cliente do escritório com esse nome (sem caixa/acento) ou um novo.
async fn cliente_por_nome(e: &AppEstado, escritorio_id: i64, nome: &str, sugestao: Option<&EmpresaSugerida>) -> Result<(i64, bool), ErroApi> {
    let alvo = normalizar_texto(nome);
    let existentes: Vec<(i64, String)> = sqlx::query_as("SELECT id, nome FROM clientes WHERE escritorio_id = ?").bind(escritorio_id).fetch_all(&e.pool).await?;
    if let Some((id, _)) = existentes.iter().find(|(_, n)| normalizar_texto(n) == alvo) {
        return Ok((*id, false));
    }
    let regime = sugestao.and_then(|s| s.regime.as_deref()).filter(|r| ["simples_nacional", "lucro_presumido", "lucro_real"].contains(r));
    let segmento = sugestao.and_then(|s| s.atividade.as_deref());
    let c = pipeline::criar_cliente(&e.pool, nome, None, regime, segmento).await?;
    sqlx::query("UPDATE clientes SET escritorio_id = ? WHERE id = ?").bind(escritorio_id).bind(c.id).execute(&e.pool).await?;
    Ok((c.id, true))
}

/// Confere a decisão antes de aceitar (erros voltam na hora, não no segundo plano).
async fn validar_decisao(pool: &SqlitePool, escritorio_id: i64, previa: &Previa, d: &Decisao) -> Result<(), ErroApi> {
    for a in &d.contas {
        let rotulo = previa.contas.iter().find(|c| c.chave == a.chave).map(|c| c.rotulo.as_str()).unwrap_or(&a.chave);
        if !grupo_valido(&a.grupo) || a.grupo == "nao_classificado" {
            return Err(ErroApi::requisicao(format!("grupo inválido para '{rotulo}': {}", a.grupo)));
        }
    }
    for x in &d.empresas {
        if let Some(c) = x.cliente_id
            && !x.ignorar
            && cliente_do_escritorio(pool, escritorio_id, c).await?.is_none()
        {
            return Err(ErroApi::nao_encontrado("cliente de destino não encontrado"));
        }
    }
    Ok(())
}

/// Fase 2: grava o que o contador aprovou. `restrito` = acesso de cliente
/// (tudo vai para a própria empresa, sem criar clientes).
pub async fn gravar(e: &AppEstado, escritorio_id: i64, previa: &Previa, decisao: &Decisao, restrito: Option<i64>, prog: &mut Progresso) -> Result<Importacao, ErroApi> {
    // contas ajustadas na revisão: valem agora e nos próximos envios
    let mut classes = previa.classes.clone();
    let mut ajustadas = 0;
    for a in &decisao.contas {
        let Some(conta) = previa.contas.iter().find(|c| c.chave == a.chave) else { continue };
        if !grupo_valido(&a.grupo) || a.grupo == "nao_classificado" {
            return Err(ErroApi::requisicao(format!("grupo inválido para '{}': {}", conta.rotulo, a.grupo)));
        }
        let categoria = a.categoria.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| conta.categoria.clone());
        if a.grupo == conta.grupo && categoria == conta.categoria {
            continue;
        }
        let tipo = tipo_do_grupo(&a.grupo).map(str::to_string).unwrap_or_else(|| conta.tipo.clone());
        if restrito.is_none() {
            memoria_leitura::lembrar_classe_do_contador(&e.pool, escritorio_id, &a.chave, Some(&categoria), &a.grupo, &tipo).await?;
        }
        classes.insert(a.chave.clone(), Classe { categoria: Some(categoria), grupo: a.grupo.clone(), tipo });
        ajustadas += 1;
    }
    if ajustadas > 0 {
        prog.etapa("revisão", "memoria", format!("{} pelo contador; valem também para os próximos envios", dados::util::qtd(ajustadas, "conta ajustada", "contas ajustadas"))).await;
    }

    // relê o arquivo guardado com o mesmo mapeamento (determinístico, sem IA)
    let (nome, bytes) = memoria_leitura::obter_arquivo(&e.pool, &e.armazem, escritorio_id, previa.arquivo_id).await?.ok_or_else(|| ErroApi::nao_encontrado("arquivo original não encontrado"))?;
    let arq = planilha::ler(&nome, &bytes).map_err(ErroApi::requisicao)?;
    let leitura = aplicar(&arq, &previa.mapeamento).map_err(ErroApi::requisicao)?;
    let do_contador = memoria_leitura::grupos_do_contador(&e.pool, escritorio_id).await?;
    let (montagens, _) = montar(&leitura, &classes, &do_contador);

    let mut empresas = Vec::new();
    let mut ignoradas = Vec::new();
    for m in montagens {
        let na_previa = previa.empresas.iter().find(|x| x.nome == m.empresa);
        let escolha = decisao.empresas.iter().find(|x| x.nome == m.empresa);
        let sugestao = na_previa.and_then(|x| x.sugestao.as_ref());
        let (cliente_id, novo) = if let Some(c) = restrito {
            (c, false)
        } else {
            match escolha {
                Some(x) if x.ignorar => {
                    ignoradas.push(m.empresa.clone());
                    continue;
                }
                Some(DestinoEmpresa { cliente_id: Some(c), .. }) => {
                    if cliente_do_escritorio(&e.pool, escritorio_id, *c).await?.is_none() {
                        return Err(ErroApi::nao_encontrado("cliente de destino não encontrado"));
                    }
                    (*c, false)
                }
                Some(DestinoEmpresa { novo_nome: Some(n), .. }) if !n.trim().is_empty() => cliente_por_nome(e, escritorio_id, n.trim(), sugestao).await?,
                _ => match na_previa.and_then(|x| x.destino.as_ref()) {
                    Some(d) => (d.cliente_id, false),
                    None => cliente_por_nome(e, escritorio_id, &m.empresa, sugestao).await?,
                },
            }
        };
        if let Some(anexo) = sugestao.and_then(|s| s.anexo_simples.as_deref()).filter(|_| novo) {
            let _ = dados::simples::configurar(&e.pool, cliente_id, Some(anexo), false).await;
        }
        let pacote = Pacote {
            arquivo: previa.arquivo.clone(),
            lancamentos: m.livro.lancamentos.clone(),
            grupos: m.livro.grupos.clone().into_iter().collect(),
            grupos_do_tipo: m.livro.grupos_do_tipo.clone(),
            arquivo_id: Some(previa.arquivo_id),
            leitura: Some(json!({"impressao": previa.impressao, "leitura_id": previa.leitura_id})),
        };
        let comparacao = comparar(&e.pool, cliente_id, &previa.impressao, &m.livro.lancamentos).await?;
        memoria_leitura::vincular_arquivo(&e.pool, previa.arquivo_id, cliente_id).await?;
        let corpo = serde_json::to_vec(&pacote).map_err(|err| ErroApi::interno(err.to_string()))?;
        let fonte = pipeline::fonte_por_estrutura(&e.pool, &e.cofre, cliente_id, "planilha_lida", &format!("Planilha: {}", previa.arquivo), &previa.impressao).await?;
        let ingestao = pipeline::ingerir(&e.pool, &e.cofre, fonte.id, Entrada::Arquivo { nome: previa.arquivo.clone(), bytes: corpo }).await?;
        prog.etapa("gravar", "motor", format!("{}: {} na base (bruto → padronizado)", m.empresa, dados::util::qtd(m.livro.lancamentos.len(), "lançamento", "lançamentos"))).await;

        let fechamento = if decisao.fechamento {
            let competencia = m.livro.competencia_padrao(&chrono::Local::now().format("%Y-%m-%d").to_string());
            prog.etapa("fechamento", if e.ia.is_some() { "ia" } else { "regras" }, format!("{}: gerando o fechamento de {competencia}…", m.empresa)).await;
            match ia::fechamento::gerar(&e.pool, e.ia.as_ref(), cliente_id, &competencia, false).await {
                Ok(f) => Some(json!({"competencia": f.competencia, "gerado_por": f.gerado_por, "verificacao": f.verificacao})),
                Err(err) => Some(json!({"competencia": competencia, "erro": err.mensagem()})),
            }
        } else {
            None
        };
        let duplicidades = dados::duplicidades::contar(&e.pool, cliente_id).await?;
        empresas.push(EmpresaImportada { cliente_id, nome: m.empresa, cliente_novo: novo, conferencia: m.conferencia, ingestao, fechamento, duplicidades, comparacao: Some(comparacao) });
    }
    prog.etapa("concluído", "motor", format!("{}{}", dados::util::qtd(empresas.len(), "empresa gravada", "empresas gravadas"), if ignoradas.is_empty() { String::new() } else { format!(", {}", dados::util::qtd(ignoradas.len(), "ignorada", "ignoradas")) })).await;
    Ok(Importacao {
        arquivo: previa.arquivo.clone(),
        arquivo_id: previa.arquivo_id,
        leitura_id: previa.leitura_id,
        leitura_por: previa.leitura_por.clone(),
        classificacao_por: previa.classificacao_por.clone(),
        etapas: prog.etapas.clone(),
        observacoes: previa.observacoes.clone(),
        mapeamento: previa.mapeamento.clone(),
        descartes: previa.descartes.clone(),
        empresas,
        ignoradas,
    })
}

// ---------- registro da importação ----------

#[derive(Debug, Clone, Serialize)]
pub struct Registro {
    pub id: i64,
    pub nome: String,
    /// lendo | revisao | gravando | concluida | erro | descartada
    pub estado: String,
    pub cliente_id: Option<i64>,
    pub etapas: Vec<Etapa>,
    pub previa: Option<Previa>,
    pub resultado: Option<Importacao>,
    pub erro: Option<String>,
    pub criada_em: String,
    pub atualizada_em: String,
}

type LinhaRegistro = (i64, String, String, Option<i64>, String, Option<String>, Option<String>, Option<String>, String, String, i64, i64);

pub async fn obter(pool: &SqlitePool, id: i64) -> Result<Option<(Registro, i64, bool)>, sqlx::Error> {
    let r: Option<LinhaRegistro> = sqlx::query_as(
        "SELECT id, nome, estado, cliente_id, etapas, previa, resultado, erro, criada_em, atualizada_em, escritorio_id, restrito_cliente FROM importacoes WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(r.map(|r| {
        (
            Registro {
                id: r.0,
                nome: r.1,
                estado: r.2,
                cliente_id: r.3,
                etapas: serde_json::from_str(&r.4).unwrap_or_default(),
                previa: r.5.and_then(|p| serde_json::from_str(&p).ok()),
                resultado: r.6.and_then(|p| serde_json::from_str(&p).ok()),
                erro: r.7,
                criada_em: r.8,
                atualizada_em: r.9,
            },
            r.10,
            r.11 == 1,
        )
    }))
}

async fn criar_registro(pool: &SqlitePool, escritorio_id: i64, u: &Usuario, cliente_id: Option<i64>, arquivo_id: i64, nome: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO importacoes (escritorio_id, cliente_id, restrito_cliente, usuario, arquivo_id, nome, estado) VALUES (?, ?, ?, ?, ?, ?, 'lendo') RETURNING id",
    )
    .bind(escritorio_id)
    .bind(cliente_id)
    .bind(u.cliente_id.is_some() as i64)
    .bind(&u.email)
    .bind(arquivo_id)
    .bind(nome)
    .fetch_one(pool)
    .await
}

async fn marcar(pool: &SqlitePool, id: i64, estado: &str, coluna: Option<(&str, String)>) -> Result<(), sqlx::Error> {
    match coluna {
        Some((c, v)) => {
            // `c` vem de uma lista fixa interna (previa | resultado | erro | decisao)
            sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE importacoes SET estado = ?, {c} = ?, atualizada_em = datetime('now') WHERE id = ?")))
                .bind(estado)
                .bind(v)
                .bind(id)
                .execute(pool)
                .await?;
        }
        None => {
            sqlx::query("UPDATE importacoes SET estado = ?, atualizada_em = datetime('now') WHERE id = ?").bind(estado).bind(id).execute(pool).await?;
        }
    }
    Ok(())
}

/// Registro visível para o usuário (mesmo escritório; acesso de cliente só o da própria empresa).
async fn registro_do_usuario(pool: &SqlitePool, u: &Usuario, id: i64) -> Result<(Registro, bool), ErroApi> {
    let (r, escritorio, restrito) = obter(pool, id).await?.ok_or_else(|| ErroApi::nao_encontrado("importação não encontrada"))?;
    if escritorio != u.escritorio_id || u.cliente_id.is_some_and(|c| r.cliente_id != Some(c)) {
        return Err(ErroApi::nao_encontrado("importação não encontrada"));
    }
    Ok((r, restrito))
}

/// Executa a fase de leitura de um registro e grava a prévia (ou o erro).
pub async fn executar_leitura(e: &AppEstado, id: i64, escritorio_id: i64, cliente_pedido: Option<i64>, arquivo_id: i64, nome: &str, bytes: &[u8]) -> Result<Previa, ErroApi> {
    let mut prog = Progresso { pool: e.pool.clone(), id, etapas: vec![] };
    match ler(e, escritorio_id, cliente_pedido, arquivo_id, nome, bytes, &mut prog).await {
        Ok(p) => {
            marcar(&e.pool, id, "revisao", Some(("previa", serde_json::to_string(&p).unwrap_or_default()))).await?;
            Ok(p)
        }
        Err(err) => {
            marcar(&e.pool, id, "erro", Some(("erro", err.mensagem.clone()))).await?;
            Err(err)
        }
    }
}

/// Executa a gravação de um registro em revisão.
pub async fn executar_gravacao(e: &AppEstado, id: i64, escritorio_id: i64, previa: &Previa, decisao: &Decisao, restrito: Option<i64>) -> Result<Importacao, ErroApi> {
    let etapas: Vec<Etapa> = obter(&e.pool, id).await?.map(|r| r.0.etapas).unwrap_or_default();
    let mut prog = Progresso { pool: e.pool.clone(), id, etapas };
    match gravar(e, escritorio_id, previa, decisao, restrito, &mut prog).await {
        Ok(r) => {
            let json = serde_json::to_string(&r).unwrap_or_default();
            // a conferência lembra as linhas que ficaram de fora: lê o resultado já gravado
            sqlx::query("UPDATE importacoes SET resultado = ? WHERE id = ?").bind(&json).bind(id).execute(&e.pool).await?;
            for emp in &r.empresas {
                if let Err(err) = dados::conferencia::rodar(&e.pool, emp.cliente_id).await {
                    tracing::warn!(cliente_id = emp.cliente_id, "conferência depois da planilha: {err}");
                }
            }
            marcar(&e.pool, id, "concluida", Some(("resultado", json))).await?;
            Ok(r)
        }
        Err(err) => {
            // volta para a revisão: o contador pode corrigir e tentar de novo
            marcar(&e.pool, id, "revisao", Some(("erro", err.mensagem.clone()))).await?;
            Err(err)
        }
    }
}

// ---------- rotas ----------

struct Envio {
    nome: String,
    bytes: Vec<u8>,
    cliente_id: Option<i64>,
    gerar_fechamento: bool,
}

async fn ler_multipart(mut multipart: Multipart) -> Result<Envio, ErroApi> {
    let mut arquivo: Option<(String, Vec<u8>)> = None;
    let mut cliente_id = None;
    let mut gerar_fechamento = true;
    while let Some(campo) = multipart.next_field().await.map_err(|err| ErroApi::requisicao(format!("multipart inválido: {err}")))? {
        match campo.name() {
            Some("arquivo") => {
                let nome = campo.file_name().unwrap_or("planilha.csv").to_string();
                let bytes = campo.bytes().await.map_err(|err| ErroApi::requisicao(format!("falha ao ler o arquivo: {err}")))?;
                arquivo = Some((nome, bytes.to_vec()));
            }
            Some("cliente_id") => cliente_id = campo.text().await.ok().and_then(|t| t.trim().parse::<i64>().ok()),
            Some("fechamento") => gerar_fechamento = campo.text().await.map(|t| t.trim() != "nao").unwrap_or(true),
            _ => {}
        }
    }
    let (nome, bytes) = arquivo.ok_or_else(|| ErroApi::requisicao("envie o arquivo no campo 'arquivo'"))?;
    if bytes.is_empty() {
        return Err(ErroApi::requisicao("arquivo vazio"));
    }
    Ok(Envio { nome, bytes, cliente_id, gerar_fechamento })
}

/// Valida o cliente pedido e guarda o arquivo original; cria o registro.
async fn preparar(e: &AppEstado, u: &Usuario, envio: &Envio) -> Result<(i64, Option<i64>, i64), ErroApi> {
    // acesso de cliente: sempre a própria empresa
    let cliente_id = u.cliente_id.or(envio.cliente_id);
    if let Some(c) = cliente_id
        && cliente_do_escritorio(&e.pool, u.escritorio_id, c).await?.is_none()
    {
        return Err(ErroApi::nao_encontrado("cliente não encontrado"));
    }
    // a impressão vai junto com o arquivo; se não der para ler, a leitura diz o motivo
    let impressao = planilha::ler(&envio.nome, &envio.bytes).map(|a| planilha::impressao(&a)).unwrap_or_default();
    let arquivo_id = memoria_leitura::guardar_arquivo(&e.pool, &e.armazem, u.escritorio_id, &envio.nome, &envio.bytes, &impressao, Some(&u.email)).await?;
    let id = criar_registro(&e.pool, u.escritorio_id, u, cliente_id, arquivo_id, &envio.nome).await?;
    Ok((id, cliente_id, arquivo_id))
}

/// Planilha que chegou sem ninguém na tela (extrato por e-mail): guarda o original, cria o
/// registro em nome de quem enviou e começa a MESMA leitura em segundo plano. A revisão e a
/// confirmação são as de sempre, na tela de Fontes do cliente. Devolve o id da importação.
pub(crate) async fn previa_sem_tela(e: &AppEstado, escritorio_id: i64, cliente_id: i64, nome: &str, bytes: Vec<u8>, por: &str) -> Result<i64, ErroApi> {
    let impressao = planilha::ler(nome, &bytes).map(|a| planilha::impressao(&a)).unwrap_or_default();
    let arquivo_id = memoria_leitura::guardar_arquivo(&e.pool, &e.armazem, escritorio_id, nome, &bytes, &impressao, Some(por)).await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO importacoes (escritorio_id, cliente_id, restrito_cliente, usuario, arquivo_id, nome, estado) VALUES (?, ?, 0, ?, ?, ?, 'lendo') RETURNING id",
    )
    .bind(escritorio_id)
    .bind(cliente_id)
    .bind(por)
    .bind(arquivo_id)
    .bind(nome)
    .fetch_one(&e.pool)
    .await?;
    segundo_plano::ler(e.clone(), id, escritorio_id, Some(cliente_id), arquivo_id, nome.to_string(), bytes);
    Ok(id)
}

/// `POST /api/importar/previa` (multipart `arquivo`, opcional `cliente_id`):
/// guarda o arquivo e devolve na hora (202) o registro em `lendo`; a leitura
/// roda em segundo plano e as etapas aparecem em `GET /api/importacoes/:id`.
/// Nada entra na base antes da confirmação.
pub async fn rota_previa(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, multipart: Multipart) -> Result<(StatusCode, Json<Registro>), ErroApi> {
    let envio = ler_multipart(multipart).await?;
    let (id, cliente_id, arquivo_id) = preparar(&e, &u, &envio).await?;
    limpar_antigas(&e.pool).await;
    segundo_plano::ler(e.clone(), id, u.escritorio_id, cliente_id, arquivo_id, envio.nome, envio.bytes);
    Ok((StatusCode::ACCEPTED, Json(registro_do_usuario(&e.pool, &u, id).await?.0)))
}

pub async fn rota_obter(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Json<Registro>, ErroApi> {
    Ok(Json(registro_do_usuario(&e.pool, &u, id).await?.0))
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct ImportacaoResumida {
    pub id: i64,
    pub nome: String,
    pub estado: String,
    pub cliente_id: Option<i64>,
    pub erro: Option<String>,
    pub criada_em: String,
    pub atualizada_em: String,
}

/// `GET /api/importacoes`: as 20 mais recentes do escritório (acesso de cliente: as da própria empresa).
pub async fn rota_listar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Vec<ImportacaoResumida>>, ErroApi> {
    let r = sqlx::query_as::<_, ImportacaoResumida>(
        "SELECT id, nome, estado, cliente_id, erro, criada_em, atualizada_em FROM importacoes
         WHERE escritorio_id = ? AND (? IS NULL OR cliente_id = ?) ORDER BY id DESC LIMIT 20",
    )
    .bind(u.escritorio_id)
    .bind(u.cliente_id)
    .bind(u.cliente_id)
    .fetch_all(&e.pool)
    .await?;
    Ok(Json(r))
}

/// `POST /api/importacoes/:id/confirmar` com a `Decisao` da revisão: valida,
/// devolve na hora (202) em `gravando` e grava em segundo plano.
pub async fn rota_confirmar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(d): Json<Decisao>) -> Result<(StatusCode, Json<Registro>), ErroApi> {
    let (r, restrito) = registro_do_usuario(&e.pool, &u, id).await?;
    let previa = r.previa.ok_or_else(|| ErroApi { status: StatusCode::CONFLICT, mensagem: format!("a importação está '{}', não em revisão", r.estado) })?;
    validar_decisao(&e.pool, u.escritorio_id, &previa, &d).await?;
    // a troca de estado é a trava: dois cliques não gravam duas vezes
    let trocou = sqlx::query("UPDATE importacoes SET estado = 'gravando', decisao = ?, erro = NULL, atualizada_em = datetime('now') WHERE id = ? AND estado = 'revisao'")
        .bind(serde_json::to_string(&d).unwrap_or_default())
        .bind(id)
        .execute(&e.pool)
        .await?
        .rows_affected();
    if trocou == 0 {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: format!("a importação está '{}', não em revisão", r.estado) });
    }
    let restrito = if restrito { r.cliente_id } else { None };
    segundo_plano::gravar(e.clone(), id, u.escritorio_id, previa, d, restrito);
    Ok((StatusCode::ACCEPTED, Json(registro_do_usuario(&e.pool, &u, id).await?.0)))
}

#[derive(Debug, Deserialize)]
pub struct Resposta {
    /// Índice da dúvida em `previa.duvidas`.
    pub duvida: usize,
    /// Índice da opção escolhida.
    pub opcao: usize,
}

#[derive(Debug, Deserialize)]
pub struct Respostas {
    pub respostas: Vec<Resposta>,
}

/// `POST /api/importacoes/:id/responder` `{respostas: [{duvida, opcao}]}`: aplica as
/// respostas ao mapeamento (validado pelo motor), memoriza a leitura como
/// confirmada pelo contador e relê o arquivo em segundo plano (202, `lendo`).
/// Nada é gravado na base; a nova prévia volta para revisão.
pub async fn rota_responder(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(r): Json<Respostas>) -> Result<(StatusCode, Json<Registro>), ErroApi> {
    let (reg, _) = registro_do_usuario(&e.pool, &u, id).await?;
    let conflito = || ErroApi { status: StatusCode::CONFLICT, mensagem: format!("a importação está '{}', não em revisão", reg.estado) };
    if reg.estado != "revisao" {
        return Err(conflito());
    }
    let previa = reg.previa.clone().ok_or_else(conflito)?;
    if r.respostas.is_empty() {
        return Err(ErroApi::requisicao("responda pelo menos uma dúvida"));
    }
    let mut mapeamento = previa.mapeamento.clone();
    for resp in &r.respostas {
        let d = previa.duvidas.get(resp.duvida).ok_or_else(|| ErroApi::requisicao(format!("dúvida {} não existe", resp.duvida)))?;
        let o = d.opcoes.get(resp.opcao).ok_or_else(|| ErroApi::requisicao(format!("opção {} não existe", resp.opcao)))?;
        let aba = d.aba.as_deref().unwrap_or_default();
        mapeamento = planilha::ajustar(&mapeamento, aba, &d.campo, &o.valor).map_err(ErroApi::requisicao)?;
    }
    let (_, bytes) = memoria_leitura::obter_arquivo(&e.pool, &e.armazem, u.escritorio_id, previa.arquivo_id)
        .await?
        .ok_or_else(|| ErroApi::requisicao("o arquivo original não está mais guardado; envie de novo"))?;
    let arq = planilha::ler(&previa.arquivo, &bytes).map_err(ErroApi::requisicao)?;
    aplicar(&arq, &mapeamento).map_err(|err| ErroApi::requisicao(format!("com essa resposta a leitura não funciona ({err}); escolha outra opção")))?;
    // a leitura confirmada pelo contador vale para este e para os próximos envios desta estrutura
    let mapa_json = serde_json::to_value(&mapeamento).unwrap_or_default();
    let empresas_json = serde_json::to_value(&previa.empresas_ia).unwrap_or_default();
    memoria_leitura::lembrar_leitura(&e.pool, u.escritorio_id, &previa.impressao, &mapa_json, &empresas_json, "contador", &previa.arquivo).await?;
    let trocou = sqlx::query("UPDATE importacoes SET estado = 'lendo', erro = NULL, atualizada_em = datetime('now') WHERE id = ? AND estado = 'revisao'")
        .bind(id)
        .execute(&e.pool)
        .await?
        .rows_affected();
    if trocou == 0 {
        return Err(conflito());
    }
    segundo_plano::ler(e.clone(), id, u.escritorio_id, reg.cliente_id, previa.arquivo_id, previa.arquivo.clone(), bytes);
    Ok((StatusCode::ACCEPTED, Json(registro_do_usuario(&e.pool, &u, id).await?.0)))
}

pub async fn rota_descartar(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<StatusCode, ErroApi> {
    let (r, _) = registro_do_usuario(&e.pool, &u, id).await?;
    if r.estado != "revisao" && r.estado != "erro" {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: format!("a importação está '{}'", r.estado) });
    }
    marcar(&e.pool, id, "descartada", None).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/importar`: tudo de uma vez (lê e grava aceitando a prévia).
/// Para integrações; a tela usa prévia + confirmação.
pub async fn rota(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, multipart: Multipart) -> Result<Json<Importacao>, ErroApi> {
    let envio = ler_multipart(multipart).await?;
    importar_direto(&e, &u, envio.nome, envio.bytes, envio.cliente_id, envio.gerar_fechamento).await.map(Json)
}

async fn importar_direto(e: &AppEstado, u: &Usuario, nome: String, bytes: Vec<u8>, cliente_id: Option<i64>, gerar_fechamento: bool) -> Result<Importacao, ErroApi> {
    let envio = Envio { nome, bytes, cliente_id, gerar_fechamento };
    let (id, cliente_id, arquivo_id) = preparar(e, u, &envio).await?;
    let previa = executar_leitura(e, id, u.escritorio_id, cliente_id, arquivo_id, &envio.nome, &envio.bytes).await?;
    let decisao = Decisao { fechamento: envio.gerar_fechamento, ..Default::default() };
    marcar(&e.pool, id, "gravando", Some(("decisao", serde_json::to_string(&decisao).unwrap_or_default()))).await?;
    executar_gravacao(e, id, u.escritorio_id, &previa, &decisao, u.cliente_id).await
}

/// Leituras lembradas pelo escritório (uma por estrutura de arquivo).
pub async fn listar_leituras(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Result<Json<Vec<memoria_leitura::LeituraMemorizada>>, ErroApi> {
    Ok(Json(memoria_leitura::listar_leituras(&e.pool, u.escritorio_id).await?))
}

/// Esquece uma leitura: o próximo envio dessa estrutura volta a ser lido pela IA.
pub async fn esquecer_leitura(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<StatusCode, ErroApi> {
    if memoria_leitura::esquecer_leitura(&e.pool, u.escritorio_id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ErroApi::nao_encontrado("leitura não encontrada"))
    }
}

/// Arquivos originais que alimentam o cliente.
pub async fn arquivos_do_cliente(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<Json<Vec<memoria_leitura::ArquivoEnviado>>, ErroApi> {
    Ok(Json(memoria_leitura::arquivos_do_cliente(&e.pool, id).await?))
}

/// Relê um arquivo guardado com a leitura atual (depois de esquecer ou corrigir).
pub async fn reler(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Json<Importacao>, ErroApi> {
    let (nome, bytes) = memoria_leitura::obter_arquivo(&e.pool, &e.armazem, u.escritorio_id, id).await?.ok_or_else(|| ErroApi::nao_encontrado("arquivo não encontrado"))?;
    Ok(Json(importar_direto(&e, &u, nome, bytes, None, true).await?))
}

/// Prévias esquecidas há mais de 7 dias saem da revisão (e o conteúdo é apagado).
async fn limpar_antigas(pool: &SqlitePool) {
    let r = sqlx::query("UPDATE importacoes SET estado = 'descartada', previa = NULL WHERE estado IN ('revisao', 'erro') AND atualizada_em < datetime('now', '-7 days')")
        .execute(pool)
        .await;
    if let Err(err) = r {
        tracing::warn!("limpeza de importações antigas: {err}");
    }
}

/// Fila das importações em segundo plano, guardada na tabela `importacoes`.
///
/// - No máximo `VAGAS` execuções ao mesmo tempo por servidor.
/// - Ao entrar na fila, o servidor ARRENDA o registro por `ARRENDAMENTO_S`
///   (troca atômica no banco) e renova enquanto espera a vaga e enquanto
///   trabalha; se alguém já arrendou, desiste. Duas execuções nunca pegam a
///   mesma importação.
/// - `varrer` (ao iniciar e a cada `VARREDURA_S`) pega o que está em `lendo`
///   ou `gravando` sem arrendamento válido: servidor que caiu, reinício.
///   Recomeça a fase a partir do arquivo guardado; gravar de novo é seguro
///   porque o pipeline identifica cada linha pelo conteúdo. Até `MAX_TENTATIVAS`.
pub mod segundo_plano {
    use std::sync::OnceLock;
    use std::time::Duration;

    use super::*;
    use tokio::sync::Semaphore;

    const VAGAS: usize = 2;
    const MAX_TENTATIVAS: i64 = 3;
    pub const ARRENDAMENTO_S: i64 = 60;
    const RENOVACAO_S: u64 = 20;
    const VARREDURA_S: u64 = 30;
    static FILA: Semaphore = Semaphore::const_new(VAGAS);

    /// Identidade deste processo na fila.
    pub fn trabalhador() -> &'static str {
        static ID: OnceLock<String> = OnceLock::new();
        ID.get_or_init(|| {
            let maquina = std::env::var("HOSTNAME").unwrap_or_else(|_| "servidor".into());
            format!("{maquina}-{}-{:x}", std::process::id(), { use rand_core::RngCore; rand_core::OsRng.next_u32() })
        })
    }

    /// Arrenda o registro se ninguém (nem este processo) tem arrendamento válido. `true` = é nosso.
    pub async fn arrendar(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
        let n = sqlx::query(
            "UPDATE importacoes SET trabalhador = ?, arrendada_ate = datetime('now', ?)
             WHERE id = ? AND estado IN ('lendo', 'gravando') AND (arrendada_ate IS NULL OR arrendada_ate < datetime('now'))",
        )
        .bind(trabalhador())
        .bind(format!("+{ARRENDAMENTO_S} seconds"))
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    /// Renova o arrendamento que já é deste processo.
    async fn renovar(pool: &SqlitePool, id: i64) {
        let r = sqlx::query("UPDATE importacoes SET arrendada_ate = datetime('now', ?) WHERE id = ? AND trabalhador = ?")
            .bind(format!("+{ARRENDAMENTO_S} seconds"))
            .bind(id)
            .bind(trabalhador())
            .execute(pool)
            .await;
        if let Err(err) = r {
            tracing::warn!("importação {id}: não foi possível renovar o arrendamento: {err}");
        }
    }

    async fn soltar(pool: &SqlitePool, id: i64) {
        let _ = sqlx::query("UPDATE importacoes SET trabalhador = NULL, arrendada_ate = NULL WHERE id = ? AND trabalhador = ?").bind(id).bind(trabalhador()).execute(pool).await;
    }

    /// Arrenda já ao entrar na fila (e renova enquanto espera a vaga e enquanto
    /// executa), roda `tarefa` e solta no fim. Se a tarefa entrar em pânico, o
    /// registro vai para `voltar_para` com erro (não fica preso).
    fn rodar<F>(pool: SqlitePool, id: i64, voltar_para: &'static str, tarefa: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        tokio::spawn(async move {
            match arrendar(&pool, id).await {
                Ok(true) => {}
                Ok(false) => return, // outro servidor (ou outra varredura) já está nela
                Err(err) => {
                    tracing::warn!("importação {id}: não foi possível arrendar: {err}");
                    return;
                }
            }
            let p = pool.clone();
            let renovacao = tokio::spawn(async move {
                let mut t = tokio::time::interval(Duration::from_secs(RENOVACAO_S));
                t.tick().await;
                loop {
                    t.tick().await;
                    renovar(&p, id).await;
                }
            });
            let vaga = FILA.acquire().await;
            let r = tokio::spawn(tarefa).await;
            drop(vaga);
            renovacao.abort();
            if let Err(err) = r {
                tracing::error!("importação {id} falhou: {err}");
                let _ = marcar(&pool, id, voltar_para, Some(("erro", "falha inesperada no servidor; tente de novo".into()))).await;
            }
            soltar(&pool, id).await;
        });
    }

    pub fn ler(e: AppEstado, id: i64, escritorio_id: i64, cliente_pedido: Option<i64>, arquivo_id: i64, nome: String, bytes: Vec<u8>) {
        let pool = e.pool.clone();
        rodar(pool, id, "erro", async move {
            let _ = executar_leitura(&e, id, escritorio_id, cliente_pedido, arquivo_id, &nome, &bytes).await;
        });
    }

    pub fn gravar(e: AppEstado, id: i64, escritorio_id: i64, previa: Previa, decisao: Decisao, restrito: Option<i64>) {
        let pool = e.pool.clone();
        rodar(pool, id, "revisao", async move {
            let _ = executar_gravacao(&e, id, escritorio_id, &previa, &decisao, restrito).await;
        });
    }

    type Interrompida = (i64, i64, Option<i64>, i64, Option<i64>, String, String, Option<String>, Option<String>, i64);

    /// Retoma o que ficou sem dono (servidor caiu ou reiniciou). Devolve quantas foram retomadas.
    /// `tolerancia_s`: só pega registros sem arrendamento parados há pelo menos esse tempo
    /// (o servidor que recebeu o envio arrenda em instantes).
    pub async fn varrer(e: AppEstado, tolerancia_s: i64) -> Result<usize, sqlx::Error> {
        limpar_antigas(&e.pool).await;
        let presas: Vec<Interrompida> = sqlx::query_as(
            "SELECT id, escritorio_id, cliente_id, restrito_cliente, arquivo_id, nome, estado, previa, decisao, tentativas
             FROM importacoes WHERE estado IN ('lendo', 'gravando')
               AND (arrendada_ate < datetime('now') OR (arrendada_ate IS NULL AND atualizada_em <= datetime('now', ?)))
             ORDER BY id",
        )
        .bind(format!("-{tolerancia_s} seconds"))
        .fetch_all(&e.pool)
        .await?;
        let mut n = 0;
        for (id, escritorio, cliente, restrito, arquivo_id, nome, estado, previa, decisao, tentativas) in presas {
            // quem conta a tentativa é quem conseguiu marcar: duas varreduras não contam duas vezes
            let marcou = sqlx::query(
                "UPDATE importacoes SET tentativas = tentativas + 1, atualizada_em = datetime('now')
                 WHERE id = ? AND tentativas = ? AND estado IN ('lendo', 'gravando')",
            )
            .bind(id)
            .bind(tentativas)
            .execute(&e.pool)
            .await?
            .rows_affected();
            if marcou == 0 {
                continue;
            }
            if tentativas + 1 > MAX_TENTATIVAS {
                let volta = if estado == "gravando" { "revisao" } else { "erro" };
                marcar(&e.pool, id, volta, Some(("erro", "interrompida várias vezes; envie de novo ou confirme outra vez".into()))).await?;
                continue;
            }
            tracing::info!("retomando a importação {id} ({estado})");
            n += 1;
            match estado.as_str() {
                "lendo" => match arquivo_id {
                    Some(a) => match memoria_leitura::obter_arquivo(&e.pool, &e.armazem, escritorio, a).await {
                        Ok(Some((_, bytes))) => ler(e.clone(), id, escritorio, cliente, a, nome, bytes),
                        Ok(None) | Err(ErroArmazem::NaoEncontrado(_)) => {
                            marcar(&e.pool, id, "erro", Some(("erro", "o arquivo original não está mais guardado".into()))).await?
                        }
                        Err(ErroArmazem::Corrompido(_)) => {
                            marcar(&e.pool, id, "erro", Some(("erro", "o arquivo original guardado está corrompido; envie de novo".into()))).await?
                        }
                        // armazenamento fora do ar: tenta de novo na próxima volta
                        Err(err) => tracing::warn!("importação {id}: arquivo original indisponível agora: {err}"),
                    },
                    None => marcar(&e.pool, id, "erro", Some(("erro", "o arquivo original não está mais guardado".into()))).await?,
                },
                _ => {
                    let p = previa.and_then(|p| serde_json::from_str::<Previa>(&p).ok());
                    let d = decisao.and_then(|d| serde_json::from_str::<Decisao>(&d).ok());
                    match (p, d) {
                        (Some(p), Some(d)) => {
                            let restrito = if restrito == 1 { cliente } else { None };
                            gravar(e.clone(), id, escritorio, p, d, restrito);
                        }
                        _ => marcar(&e.pool, id, "erro", Some(("erro", "não foi possível retomar a gravação; envie de novo".into()))).await?,
                    }
                }
            }
        }
        Ok(n)
    }

    /// Varre ao iniciar e depois a cada `VARREDURA_S` segundos.
    pub fn iniciar(e: AppEstado) {
        tokio::spawn(async move {
            let mut t = tokio::time::interval(Duration::from_secs(VARREDURA_S));
            loop {
                t.tick().await;
                match varrer(e.clone(), VARREDURA_S as i64).await {
                    Ok(0) => {}
                    Ok(n) => tracing::info!("{n} importação(ões) retomada(s) pela fila"),
                    Err(err) => tracing::error!("varredura da fila de importações: {err}"),
                }
            }
        });
    }
}

// ---------- desfazer a importação de um arquivo ----------

impl From<dados::desfazer::ErroDesfazer> for ErroApi {
    fn from(e: dados::desfazer::ErroDesfazer) -> Self {
        match e {
            dados::desfazer::ErroDesfazer::Conflito(m) => ErroApi { status: StatusCode::CONFLICT, mensagem: m },
            dados::desfazer::ErroDesfazer::NaoEncontrado => ErroApi::nao_encontrado("arquivo não encontrado neste cliente"),
            dados::desfazer::ErroDesfazer::Banco(b) => b.into(),
        }
    }
}

/// `GET /api/clientes/:id/arquivos/:arquivo/desfazer`: o que sai se a importação for desfeita (nada muda).
pub async fn previa_desfazer(State(e): State<AppEstado>, Path((id, arquivo)): Path<(i64, i64)>) -> Result<Json<dados::desfazer::PreviaDesfazer>, ErroApi> {
    Ok(Json(dados::desfazer::previa(&e.pool, id, arquivo).await?))
}

/// `POST /api/clientes/:id/arquivos/:arquivo/desfazer` com a confirmação: tira o que veio do arquivo e
/// registra na auditoria quantos lançamentos e quanto saiu.
pub(crate) async fn desfazer(
    State(e): State<AppEstado>,
    Path((id, arquivo)): Path<(i64, i64)>,
    Json(c): Json<dados::desfazer::Confirmacao>,
) -> Result<(Extension<crate::acesso::DetalheAuditoria>, Json<dados::desfazer::Desfeito>), ErroApi> {
    let r = dados::desfazer::desfazer(&e.pool, id, arquivo, &c).await?;
    let p = &r.previa;
    let reais = crate::piloto::reais;
    let mut detalhe = format!(
        "Desfez a importação de {}: {} (entradas {}, saídas {})",
        p.arquivo,
        dados::util::qtd(r.apagados as usize, "lançamento saiu", "lançamentos saíram"),
        reais(p.entradas),
        reais(p.saidas)
    );
    if !p.aprovados.is_empty() {
        detalhe.push_str(&format!("; mês aprovado sem mudar até reabrir: {}", p.aprovados.join(", ")));
    }
    if r.editados_mantidos > 0 {
        detalhe.push_str(&format!("; {} à mão", dados::util::qtd(r.editados_mantidos as usize, "ficou por ter sido editado", "ficaram por terem sido editados")));
    }
    Ok((Extension(crate::acesso::DetalheAuditoria(detalhe)), Json(r)))
}
