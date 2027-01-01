//! Rotas dos honorários do escritório e da cobrança por Pix (demanda L8). Ver `dados::honorarios`.
//! Quem vê o quê fica em `acesso::permitido`: o sócio cadastra; a equipe com a permissão
//! "vê honorários" vê a carteira e marca envio e pagamento; o cliente vê as dele no portal.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use chrono::Local;
use dados::honorarios::{self as h, Cadastro, ErroHonorario, Pix};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::acesso::{self, Usuario};
use crate::api::{AppEstado, ErroApi, exigir_cliente};

impl From<ErroHonorario> for ErroApi {
    fn from(e: ErroHonorario) -> Self {
        match e {
            ErroHonorario::Invalido(m) => ErroApi::requisicao(m),
            ErroHonorario::NaoEncontrado(m) => ErroApi::nao_encontrado(m),
            ErroHonorario::Banco(b) => b.into(),
        }
    }
}

#[derive(Deserialize)]
pub struct FiltroMes {
    pub mes: Option<String>,
}

/// GET /api/honorarios?mes=AAAA-MM: a carteira do mês (padrão: o mês de hoje).
pub async fn rota_carteira(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(f): Query<FiltroMes>) -> Result<Json<h::Carteira>, ErroApi> {
    let hoje = Local::now().date_naive();
    let mes = f.mes.filter(|m| !m.is_empty()).unwrap_or_else(|| hoje.format("%Y-%m").to_string());
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    Ok(Json(h::carteira(&e.pool, u.escritorio_id, &ids, &mes, hoje, &crate::contas::app_url()).await?))
}

/// PUT /api/honorarios/pix `{chave, recebedor, cidade}` (só o sócio)
pub async fn rota_pix(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(p): Json<Pix>) -> Result<Json<Pix>, ErroApi> {
    Ok(Json(h::salvar_pix(&e.pool, u.escritorio_id, &p, &u.nome).await?))
}

#[derive(Deserialize)]
pub struct NovoCadastro {
    /// "1.234,56"
    pub valor: String,
    pub dia_vencimento: i64,
    pub inicio: String,
    pub reajuste: String,
    pub indice: Option<String>,
    /// "4,5" (por cento)
    pub percentual: Option<String>,
    pub mes_reajuste: Option<i64>,
    #[serde(default = "sim")]
    pub ativo: bool,
}

fn sim() -> bool {
    true
}

/// PUT /api/clientes/{id}/honorario (só o sócio)
pub async fn rota_cadastro(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(n): Json<NovoCadastro>) -> Result<Json<Value>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let antes = h::cadastro(&e.pool, id).await?;
    let c = Cadastro {
        valor_centavos: h::ler_valor(&n.valor)?,
        dia_vencimento: n.dia_vencimento,
        inicio: n.inicio.trim().to_string(),
        reajuste: n.reajuste,
        indice: n.indice,
        reajuste_pontos: h::ler_percentual(n.percentual.as_deref().unwrap_or(""))?,
        mes_reajuste: n.mes_reajuste,
        ultimo_reajuste: antes.and_then(|a| a.ultimo_reajuste),
        ativo: n.ativo,
    };
    h::salvar_cadastro(&e.pool, id, &c, &u.nome, Local::now().date_naive()).await?;
    Ok(Json(json!({"cadastro": h::cadastro(&e.pool, id).await?})))
}

#[derive(Deserialize)]
pub struct NovoExtra {
    pub competencia: String,
    pub descricao: String,
    pub valor: String,
}

/// POST /api/clientes/{id}/honorario/extras (só o sócio)
pub async fn rota_extra(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(n): Json<NovoExtra>) -> Result<(StatusCode, Json<Value>), ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let extra = h::incluir_extra(&e.pool, id, n.competencia.trim(), &n.descricao, h::ler_valor(&n.valor)?, &u.nome).await?;
    Ok((StatusCode::CREATED, Json(json!({"extra_id": extra}))))
}

/// DELETE /api/clientes/{id}/honorario/extras/{extra} (só o sócio)
pub async fn rota_remover_extra(State(e): State<AppEstado>, Path((id, extra)): Path<(i64, i64)>) -> Result<StatusCode, ErroApi> {
    h::remover_extra(&e.pool, id, extra).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GET /api/clientes/{id}/cobrancas: as cobranças do cliente, com o Pix e o QR code das abertas.
pub async fn rota_do_cliente(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Result<Json<Vec<h::Cobranca>>, ErroApi> {
    Ok(Json(h::do_cliente(&e.pool, u.escritorio_id, id, Local::now().date_naive(), &crate::contas::app_url()).await?))
}

/// POST /api/clientes/{id}/cobrancas/{cobranca}/enviada
pub async fn rota_enviada(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path((id, c)): Path<(i64, i64)>) -> Result<Json<Value>, ErroApi> {
    h::marcar_enviada(&e.pool, id, c, &u.nome).await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct Paga {
    pub paga: bool,
}

/// POST /api/clientes/{id}/cobrancas/{cobranca}/paga `{paga}`: manual, sem confirmação do banco.
pub async fn rota_paga(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path((id, c)): Path<(i64, i64)>, Json(p): Json<Paga>) -> Result<Json<Value>, ErroApi> {
    h::marcar_paga(&e.pool, id, c, p.paga, &u.nome).await?;
    Ok(Json(json!({"paga": p.paga})))
}

#[derive(Deserialize)]
pub struct Permissao {
    pub ve_honorarios: bool,
}

/// PUT /api/usuarios/{id}/honorarios `{ve_honorarios}`: o sócio dá ou tira a permissão de um analista.
pub async fn rota_permissao(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>, Json(p): Json<Permissao>) -> Result<Json<Value>, ErroApi> {
    let n = sqlx::query("UPDATE usuarios SET ve_honorarios = ? WHERE id = ? AND escritorio_id = ? AND papel = 'analista'")
        .bind(p.ve_honorarios)
        .bind(id)
        .bind(u.escritorio_id)
        .execute(&e.pool)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ErroApi::nao_encontrado("analista não encontrado (o sócio sempre vê; o cliente nunca)"));
    }
    Ok(Json(json!({"ve_honorarios": p.ve_honorarios})))
}
