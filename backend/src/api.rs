//! Rotas HTTP (contrato em docs/contrato-api.md).

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Extension, Json, Router};

use crate::acesso::{self, Usuario};
use chrono::{Duration, Local, NaiveDate};
use dados::cofre::Cofre;
use dados::fontes::{self, Entrada};
use dados::pipeline::{self, ErroPipeline};
use futures::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tokio::sync::mpsc;
use tower_http::cors::CorsLayer;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::ia::{self, Ia, agente};

pub struct Estado {
    pub pool: SqlitePool,
    pub pool_leitura: SqlitePool,
    pub cofre: Cofre,
    pub ia: Option<Ia>,
    /// Arquivos originais (fora do banco). Ver `dados::armazem`.
    pub armazem: dados::armazem::Armazem,
}

pub type AppEstado = Arc<Estado>;

// ---------- erros JSON ----------

#[derive(Debug)]
pub struct ErroApi {
    pub status: StatusCode,
    pub mensagem: String,
}

impl ErroApi {
    pub fn requisicao(m: impl Into<String>) -> Self {
        ErroApi { status: StatusCode::BAD_REQUEST, mensagem: m.into() }
    }
    pub fn nao_encontrado(m: impl Into<String>) -> Self {
        ErroApi { status: StatusCode::NOT_FOUND, mensagem: m.into() }
    }
    pub fn interno(m: impl Into<String>) -> Self {
        ErroApi { status: StatusCode::INTERNAL_SERVER_ERROR, mensagem: m.into() }
    }
}

impl IntoResponse for ErroApi {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"erro": self.mensagem}))).into_response()
    }
}

impl From<sqlx::Error> for ErroApi {
    fn from(e: sqlx::Error) -> Self {
        // o detalhe (SQL, nome de tabela, restrição) fica no registro do servidor, não vai para quem pediu
        tracing::error!("erro de banco: {e}");
        ErroApi { status: StatusCode::INTERNAL_SERVER_ERROR, mensagem: "erro interno ao consultar os dados; tente de novo em instantes".into() }
    }
}

impl From<dados::armazem::ErroArmazem> for ErroApi {
    fn from(e: dados::armazem::ErroArmazem) -> Self {
        use dados::armazem::ErroArmazem as E;
        match e {
            E::Banco(b) => b.into(),
            E::NaoEncontrado(_) => ErroApi::nao_encontrado("o arquivo original não está mais guardado"),
            outro => {
                tracing::error!("armazenamento de arquivos: {outro}");
                let mensagem = match outro {
                    E::Corrompido(_) => "o arquivo original guardado está corrompido; envie a planilha de novo",
                    _ => "não consegui buscar o arquivo original agora (armazenamento de arquivos fora do ar); tente de novo em alguns minutos",
                };
                ErroApi { status: StatusCode::SERVICE_UNAVAILABLE, mensagem: mensagem.into() }
            }
        }
    }
}

impl From<dados::agenda::ErroAgenda> for ErroApi {
    fn from(e: dados::agenda::ErroAgenda) -> Self {
        match e {
            dados::agenda::ErroAgenda::Invalido(m) if m.contains("não encontrada") => ErroApi::nao_encontrado(m),
            dados::agenda::ErroAgenda::Invalido(m) => ErroApi::requisicao(m),
            dados::agenda::ErroAgenda::Banco(b) => b.into(),
        }
    }
}

impl From<ErroPipeline> for ErroApi {
    fn from(e: ErroPipeline) -> Self {
        match e {
            ErroPipeline::NaoEncontrado(m) => ErroApi::nao_encontrado(m),
            ErroPipeline::Invalido(m) => ErroApi::requisicao(m),
            outro => {
                tracing::error!("erro no pipeline: {outro}");
                ErroApi { status: StatusCode::INTERNAL_SERVER_ERROR, mensagem: outro.to_string() }
            }
        }
    }
}

type Resultado<T> = Result<Json<T>, ErroApi>;

pub(crate) async fn exigir_cliente(pool: &SqlitePool, id: i64) -> Result<pipeline::Cliente, ErroApi> {
    pipeline::obter_cliente(pool, id).await?.ok_or_else(|| ErroApi::nao_encontrado(format!("cliente {id} não encontrado")))
}

impl From<dados::lgpd::ErroLgpd> for ErroApi {
    fn from(e: dados::lgpd::ErroLgpd) -> Self {
        match e {
            dados::lgpd::ErroLgpd::Ocupado(m) => ErroApi { status: StatusCode::CONFLICT, mensagem: m.into() },
            dados::lgpd::ErroLgpd::Banco(b) => b.into(),
            outro => ErroApi::interno(outro.to_string()),
        }
    }
}

/// LGPD: o `.zip` com todos os dados e arquivos de um cliente (sócio). Sai do disco em pedaços:
/// a memória não depende do tamanho da empresa.
async fn exportar_cliente(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<axum::response::Response, ErroApi> {
    use tokio::io::AsyncReadExt;
    let cliente = exigir_cliente(&e.pool, id).await?;
    let arquivo = dados::lgpd::exportar(&e.pool, &e.armazem, id).await?;
    let tamanho = arquivo.metadata().map_err(|err| ErroApi::interno(err.to_string()))?.len();
    let mut arquivo = tokio::fs::File::from_std(arquivo);
    let corpo = axum::body::Body::from_stream(async_stream::stream! {
        loop {
            let mut pedaco = Vec::with_capacity(64 * 1024);
            match arquivo.read_buf(&mut pedaco).await {
                Ok(0) => break,
                Ok(_) => yield Ok::<_, std::io::Error>(pedaco),
                Err(err) => { yield Err(err); break; }
            }
        }
    });
    let nome: String = dados::util::normalizar_texto(&cliente.nome).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let cabecalhos = [
        (header::CONTENT_TYPE, "application/zip".to_string()),
        (header::CONTENT_LENGTH, tamanho.to_string()),
        // já vem comprimido: a compressão do servidor só gastaria tempo
        (header::CONTENT_ENCODING, "identity".to_string()),
        (header::CACHE_CONTROL, "no-store".to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"ledvia-{nome}.zip\"")),
    ];
    Ok((cabecalhos, corpo).into_response())
}

/// O que o sócio precisa saber antes de excluir (`GET /api/clientes/:id/exclusao`).
async fn antes_de_excluir(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Value> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(json!({"arquivos_com_outras_empresas": dados::lgpd::antes_de_excluir(&e.pool, id).await?})))
}

/// LGPD: exclui o cliente e todos os dados dele (sócio). A auditoria guarda que a exclusão aconteceu.
async fn excluir_cliente(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<StatusCode, ErroApi> {
    dados::lgpd::excluir(&e.pool, &e.armazem, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Catálogo das fórmulas do motor (a IA não calcula; estas contas, sim).
async fn formulas() -> Json<&'static [dados::formulas::Formula]> {
    Json(dados::formulas::FORMULAS)
}

/// Fonte e validade das regras, com o dia de hoje do servidor: a tela avisa ao lado do valor
/// quando a regra usada venceu, vence em 30 dias ou está a confirmar.
async fn regras() -> Json<motor::regras::Pacote> {
    Json(motor::regras::pacote(&Local::now().date_naive().to_string()))
}

// ---------- rotas ----------

static INICIO: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

pub fn rotas(estado: AppEstado) -> Router {
    INICIO.get_or_init(std::time::Instant::now);
    let api = Router::new()
        .route("/api/saude", get(saude))
        .route("/api/formulas", get(formulas))
        .route("/api/regras", get(regras))
        .route("/api/clientes", get(listar_clientes).post(criar_cliente))
        .route("/api/demo", post(demo))
        .route("/api/clientes/{id}/resumo", get(resumo))
        .route("/api/fontes/catalogo", get(catalogo))
        .route("/api/clientes/{id}/fontes", get(listar_fontes).post(criar_fonte))
        .route("/api/fontes/{id}/sincronizar", post(sincronizar))
        .route("/api/fontes/{id}/reprocessar", post(reprocessar))
        .route("/api/fontes/{id}/aceitar-contrato", post(aceitar_contrato))
        .route("/api/fontes/{id}/agendamento", put(definir_agendamento))
        .route("/api/clientes/{id}/saude-fontes", get(saude_fontes))
        .route("/api/clientes/{id}/notas-governo", get(crate::notas_gov::rota_estado))
        .route("/api/clientes/{id}/notas-governo/certificado", post(crate::notas_gov::rota_enviar_certificado).delete(crate::notas_gov::rota_remover_certificado))
        .route("/api/clientes/{id}/notas-governo/buscar", post(crate::notas_gov::rota_buscar))
        .route("/api/clientes/{id}/arquivos", get(crate::importar::arquivos_do_cliente).post(enviar_arquivo).layer(DefaultBodyLimit::max(MAX_ENVIO_NOTAS)))
        .route("/api/importar", post(crate::importar::rota))
        .route("/api/importar/previa", post(crate::importar::rota_previa))
        .route("/api/importacoes", get(crate::importar::rota_listar))
        .route("/api/ia/registro", get(crate::ia::registro::rota))
        .route("/api/importacoes/{id}", get(crate::importar::rota_obter))
        .route("/api/importacoes/{id}/confirmar", post(crate::importar::rota_confirmar))
        .route("/api/importacoes/{id}/descartar", post(crate::importar::rota_descartar))
        .route("/api/importacoes/{id}/responder", post(crate::importar::rota_responder))
        .route("/api/acoes", get(crate::acoes::listar))
        .route("/api/preparos", get(crate::preparo::rota_listar).post(crate::preparo::rota_preparar))
        .route("/api/preparos/{id}", get(crate::preparo::rota_obter))
        .route("/api/rotinas", get(crate::rotinas::rota_listar).post(crate::rotinas::rota_criar))
        .route("/api/rotinas/rascunho", post(crate::rotinas::rota_rascunho))
        .route("/api/rotinas/{id}", patch(crate::rotinas::rota_alterar).delete(crate::rotinas::rota_apagar))
        .route("/api/rotinas/{id}/executar", post(crate::rotinas::rota_executar))
        .route("/api/acoes/{id}/aprovar", post(crate::acoes::aprovar))
        .route("/api/acoes/{id}/recusar", post(crate::acoes::recusar))
        .route("/api/leituras", get(crate::importar::listar_leituras))
        .route("/api/leituras/{id}", delete(crate::importar::esquecer_leitura))
        .route("/api/arquivos-enviados/{id}/reler", post(crate::importar::reler))
        .route("/api/clientes/{id}/arquivos/{arquivo}/desfazer", get(crate::importar::previa_desfazer).post(crate::importar::desfazer))
        .route("/api/clientes/{id}/duplicidades", get(listar_duplicidades).post(decidir_duplicidade))
        .route("/api/clientes/{id}/duplicidades/{decisao}", delete(desfazer_duplicidade))
        .route("/api/clientes/{id}/exclusoes-origem", get(listar_exclusoes))
        .route("/api/clientes/{id}/conferencia", get(ver_conferencia).post(rodar_conferencia))
        .route("/api/clientes/{id}/contas-bancarias/{conta}/saldo-inicial", put(definir_saldo_inicial))
        .route("/api/clientes/{id}/exclusoes-origem/aplicar", post(aplicar_exclusoes))
        .route("/api/clientes/{id}/exclusoes-origem/{exclusao}", delete(desfazer_exclusao))
        .route("/api/clientes/{id}/ingestoes", get(listar_ingestoes))
        .route("/api/clientes/{id}/fechamentos", get(listar_fechamentos).post(gerar_fechamento))
        .route("/api/clientes/{id}/fpa", get(fpa))
        .route("/api/clientes/{id}/orcamento", put(salvar_orcamento))
        .route("/api/clientes/{id}/orcamento/importar", post(importar_orcamento))
        .route("/api/clientes/{id}/plano-contas", get(plano_contas))
        .route("/api/clientes/{id}/avisos", get(listar_avisos))
        .route("/api/carteira", get(carteira))
        .route("/api/carteira/importar/previa", post(crate::carteira_importar::rota_previa).layer(DefaultBodyLimit::max(crate::carteira_importar::MAX_ARQUIVO)))
        .route("/api/carteira/importar", post(crate::carteira_importar::rota_importar).layer(DefaultBodyLimit::max(crate::carteira_importar::MAX_ARQUIVO)))
        .route("/api/carteira/importacoes", get(crate::carteira_importar::rota_listar))
        .route("/api/carteira/importacoes/{id}/desfazer", post(crate::carteira_importar::rota_desfazer))
        .route("/api/carteira/cadastro-pendente", get(crate::carteira_importar::rota_pendencias))
        .route("/api/escritorio/afetados", get(afetados))
        .route("/api/avisos-do-mes", get(avisos_da_carteira))
        .route("/api/clientes/{id}/avisos-do-mes", get(avisos_do_mes))
        .route("/api/operacao", get(operacao))
        .route("/api/envios", get(envios))
        .route("/api/saude-dados", get(saude_dados))
        .route("/api/oportunidades", get(crate::oportunidades::rota_carteira))
        .route("/api/reforma/decisao", get(crate::oportunidades::rota_decisao_reforma))
        .route("/api/clientes/{id}/oportunidades", get(crate::oportunidades::rota_cliente))
        .route("/api/clientes/{id}/oportunidades/decisao", post(crate::oportunidades::rota_decidir))
        .route("/api/diagnosticos", get(crate::diagnostico::rota_carteira))
        .route("/api/clientes/{id}/diagnostico", get(crate::diagnostico::rota_cliente))
        .route("/api/piloto", get(crate::piloto::rota_painel))
        .route("/api/piloto/configuracao", put(crate::piloto::rota_configurar))
        .route("/api/piloto/linha-de-base", post(crate::piloto::rota_base))
        .route("/api/piloto/linha-de-base/{id}", delete(crate::piloto::rota_apagar_base))
        .route("/api/piloto/ocorrencias", post(crate::piloto::rota_ocorrencia))
        .route("/api/piloto/eventos", post(crate::piloto::rota_evento))
        .route("/api/piloto/exportar", get(crate::piloto::rota_exportar))
        .route("/api/clientes/{id}/plano-contas/{categoria}", put(reclassificar))
        .route("/api/clientes/{id}/fechamentos/{competencia}/pendencias", get(pendencias_do_mes))
        .route("/api/clientes/{id}/fechamentos/{competencia}/resumo-revisao", get(resumo_da_revisao))
        .route("/api/clientes/{id}/fechamentos/{competencia}/revisao", post(revisar_fechamento).delete(reabrir_fechamento))
        .route("/api/fechamentos/fila", get(fila_fechamentos))
        .route("/api/fechamentos/lote", post(gerar_lote))
        .route("/api/fechamentos/lotes", get(listar_lotes))
        .route("/api/fechamentos/lotes/{lote}", get(obter_lote))
        .route("/api/escritorio/configuracao", get(obter_configuracao).put(salvar_configuracao))
        .route("/api/escritorio/marca", get(crate::marca::rota_obter).put(crate::marca::rota_nome))
        .route(
            "/api/escritorio/marca/logo",
            get(crate::marca::rota_logo).put(crate::marca::rota_enviar_logo).delete(crate::marca::rota_remover_logo).layer(DefaultBodyLimit::max(dados::marca::MAX_BYTES)),
        )
        .route("/api/clientes/{id}/fechamentos/{competencia}/explicacao", put(editar_explicacao))
        .route("/api/clientes/{id}/fechamentos/{competencia}/edicoes", get(listar_edicoes))
        .route("/api/clientes/{id}/fechamentos/{competencia}/exportar", get(crate::relatorio::rota_exportar))
        .route("/api/clientes/{id}/fechamentos/{competencia}/pacote/exportar", get(crate::relatorio::rota_pacote))
        .route("/api/clientes/{id}/sugestoes/categorias", get(sugestoes_categoria))
        .route("/api/clientes/{id}/sugestoes/categorias/aceitar", post(aceitar_categorias))
        .route("/api/clientes/{id}/sugestoes/conciliacao", get(sugestoes_conciliacao))
        .route("/api/clientes/{id}/conciliacao", post(conciliar_manual))
        .route("/api/clientes/{id}/conciliacao/{movimento}", delete(desfazer_conciliacao))
        .route("/api/clientes/{id}/recibo", get(recibo))
        .route("/api/clientes/{id}/lancamentos/{lanc}/origem", get(origem_lancamento))
        .route("/api/clientes/{id}/ponte", get(ponte))
        .route("/api/clientes/{id}/contabil/balancete", get(balancete))
        .route("/api/clientes/{id}/contabil/razao", get(razao))
        .route("/api/clientes/{id}/contabil/diario", get(diario))
        .route("/api/clientes/{id}/dominio", get(crate::dominio::rota_preparo))
        .route("/api/clientes/{id}/dominio/contas", put(crate::dominio::rota_depara))
        .route("/api/clientes/{id}/dominio/exportar", get(crate::dominio::rota_exportar))
        .route("/api/clientes/{id}/checklist", get(checklist_cliente).post(checklist_avulso))
        .route("/api/clientes/{id}/checklist/{item}", patch(checklist_alterar).delete(checklist_remover))
        .route("/api/checklist", get(checklist_carteira))
        .route("/api/clientes/{id}/papeis", get(papeis_listar))
        .route("/api/clientes/{id}/papeis/{conta}", get(papel_detalhe).put(papel_editar))
        .route("/api/clientes/{id}/papeis/{conta}/itens", post(papel_item))
        .route("/api/clientes/{id}/papeis/{conta}/itens/{item}", delete(papel_remover_item))
        .route("/api/clientes/{id}/papeis/{conta}/assinar", post(papel_assinar))
        .route("/api/clientes/{id}/ajustes", get(crate::acoes::ajustes_painel))
        .route("/api/clientes/{id}/ajustes/agente", post(crate::acoes::ajustes_agente))
        .route("/api/clientes/{id}/ajustes/propor", post(crate::acoes::ajustes_propor))
        .route("/api/clientes/{id}/ajustes/propostas/{proposta}", put(crate::acoes::ajustes_categoria))
        .route("/api/clientes/{id}/ajustes/{ajuste}/desfazer", post(crate::acoes::ajustes_desfazer))
        .route("/api/checklist/modelo", get(checklist_modelo).put(checklist_salvar_modelo))
        .route("/api/clientes/{id}/por-que-mudou", get(por_que_mudou))
        .route("/api/clientes/{id}/notas", get(notas_do_mes))
        .route("/api/clientes/{id}/caixa-13-semanas", get(caixa_13_semanas))
        .route("/api/clientes/{id}/resultado-por-dia", get(resultado_por_dia))
        .route("/api/clientes/{id}/benchmark", get(benchmark))
        .route("/api/clientes/{id}/cnae", put(definir_cnae))
        .route("/api/clientes/{id}/anotacoes", post(crate::memoria::rota_salvar))
        .route("/api/clientes/{id}/anotacoes/{anotacao}", delete(crate::memoria::rota_apagar))
        .route("/api/memoria", get(crate::memoria::rota_listar))
        .route("/api/tokens-api", get(crate::tokens_api::rota_listar).post(crate::tokens_api::rota_criar))
        .route("/api/tokens-api/{id}", delete(crate::tokens_api::rota_revogar))
        .route("/mcp", post(crate::mcp::receber).get(crate::mcp::sem_fluxo).delete(crate::mcp::sem_fluxo))
        .route("/api/clientes/{id}/simples", get(simples))
        .route("/api/clientes/{id}/simples/separado", get(simples_separado))
        .route("/api/clientes/{id}/presumido", get(presumido))
        .route("/api/clientes/{id}/mei", get(mei))
        .route("/api/clientes/{id}/comparar-regimes", get(comparar_regimes))
        .route("/api/clientes/{id}/reforma", get(reforma))
        .route("/api/clientes/{id}/tributacao", put(salvar_tributacao))
        .route("/api/clientes/{id}/simulacao", post(simulacao))
        .route("/api/obrigacoes", get(crate::obrigacoes::rota_painel))
        .route("/api/clientes/{id}/obrigacoes/perfil", put(crate::obrigacoes::rota_perfil))
        .route("/api/clientes/{id}/obrigacoes/responsavel", put(crate::obrigacoes::rota_responsavel))
        .route("/api/clientes/{id}/guias", get(crate::obrigacoes::rota_do_cliente).post(crate::obrigacoes::rota_enviar).layer(DefaultBodyLimit::max(dados::pedidos::MAX_ANEXO + 64 * 1024)))
        .route("/api/clientes/{id}/guias/{guia}/paga", post(crate::obrigacoes::rota_paga))
        .route("/api/clientes/{id}/guias/{guia}/arquivo", get(crate::obrigacoes::rota_arquivo))
        .route("/api/clientes/{id}/pgdas", get(crate::pgdas::rota_memoria))
        .route("/api/clientes/{id}/pgdas/exportar", get(crate::pgdas::rota_exportar_memoria))
        .route("/api/clientes/{id}/defis", get(crate::pgdas::rota_defis))
        .route("/api/clientes/{id}/defis/exportar", get(crate::pgdas::rota_exportar_defis))
        .route("/api/honorarios", get(crate::honorarios::rota_carteira))
        .route("/api/honorarios/pix", put(crate::honorarios::rota_pix))
        .route("/api/clientes/{id}/honorario", put(crate::honorarios::rota_cadastro))
        .route("/api/clientes/{id}/honorario/extras", post(crate::honorarios::rota_extra))
        .route("/api/clientes/{id}/honorario/extras/{extra}", delete(crate::honorarios::rota_remover_extra))
        .route("/api/clientes/{id}/cobrancas", get(crate::honorarios::rota_do_cliente))
        .route("/api/clientes/{id}/cobrancas/{cobranca}/enviada", post(crate::honorarios::rota_enviada))
        .route("/api/clientes/{id}/cobrancas/{cobranca}/paga", post(crate::honorarios::rota_paga))
        .route("/api/usuarios/{id}/honorarios", put(crate::honorarios::rota_permissao))
        .route("/api/clientes/{id}/pedidos", get(listar_pedidos).post(criar_pedido))
        .route("/api/clientes/{id}/pedidos/rascunho", get(rascunho_pedido))
        .route("/api/clientes/{id}/pedidos/versao", get(versao_pedidos))
        .route("/api/clientes/{id}/pedidos/{pedido}/enviar", post(enviar_pedido))
        .route("/api/clientes/{id}/pedidos/{pedido}/resposta", post(responder_pedido))
        .route("/api/clientes/{id}/pedidos/{pedido}/resolver", post(resolver_pedido))
        .route("/api/clientes/{id}/pedidos/{pedido}/devolver", post(devolver_pedido))
        .route("/api/clientes/{id}/pedidos/{pedido}/descartar", post(descartar_pedido))
        .route("/api/clientes/{id}/pedidos/{pedido}/lembrar", post(crate::whatsapp::rota_lembrar))
        .route("/api/clientes/{id}/pedidos/{pedido}/respostas/{resposta}/anexo", get(crate::whatsapp::rota_anexo))
        .route("/api/clientes/{id}/whatsapp", get(crate::whatsapp::rota_obter).put(crate::whatsapp::rota_definir))
        .route("/api/publico/pedidos/{token}", get(crate::whatsapp::rota_publico))
        .route("/api/publico/pedidos/{token}/respostas", post(crate::whatsapp::rota_publico_responder))
        .route("/api/publico/erros-tela", post(crate::observabilidade::rota_erro_tela).layer(DefaultBodyLimit::max(16 * 1024)))
        .route("/api/publico/whatsapp", get(crate::whatsapp::rota_verificar).post(crate::whatsapp::rota_webhook))
        .route("/api/publico/email/extrato", post(crate::email_entrada::rota_entrada).layer(DefaultBodyLimit::max(dados::email_entrada::MAX_MENSAGEM)))
        .route("/api/clientes/{id}/email-entrada", get(crate::email_entrada::rota_obter))
        .route("/api/clientes/{id}/email-entrada/trocar", post(crate::email_entrada::rota_trocar))
        .route("/api/clientes/{id}/email-entrada/remetentes", post(crate::email_entrada::rota_aprovar_remetente))
        .route("/api/clientes/{id}/email-entrada/remetentes/{remetente}", delete(crate::email_entrada::rota_remover_remetente))
        .route("/api/clientes/{id}/email-entrada/mensagens/{mensagem}/aprovar", post(crate::email_entrada::rota_aprovar))
        .route("/api/clientes/{id}/email-entrada/mensagens/{mensagem}/recusar", post(crate::email_entrada::rota_recusar))
        .route("/api/clientes/{id}/folha", get(crate::folha::rota_listar))
        .route("/api/clientes/{id}/folha/previa", post(crate::folha::rota_previa).layer(DefaultBodyLimit::max(dados::folha::MAX_ARQUIVO + 64 * 1024)))
        .route("/api/clientes/{id}/folha/reler", post(crate::folha::rota_reler))
        .route("/api/clientes/{id}/folha/lancar", post(crate::folha::rota_lancar))
        .route("/api/chat", post(chat))
        .route("/api/configuracao-inicial", post(acesso::configuracao_inicial))
        .route("/api/login", post(acesso::login))
        .route("/api/cadastro", post(crate::contas::cadastrar_escritorio))
        .route("/api/senha/esqueci", post(crate::contas::esqueci_senha))
        .route("/api/senha/token", get(crate::contas::consultar_token))
        .route("/api/senha/redefinir", post(crate::contas::redefinir_senha))
        .route("/api/2fa/iniciar", post(crate::contas::iniciar_2fa))
        .route("/api/2fa/ativar", post(crate::contas::ativar_2fa))
        .route("/api/2fa/desativar", post(crate::contas::desativar_2fa))
        .route("/api/2fa/codigos", get(crate::contas::codigos_restantes).post(crate::contas::gerar_codigos))
        .route("/api/usuarios/{id}/2fa", delete(crate::contas::zerar_2fa))
        .route("/api/usuarios/{id}/convite", post(crate::contas::reenviar_convite))
        .route("/api/logout", post(acesso::logout))
        .route("/api/eu", get(acesso::eu))
        .route("/api/usuarios", get(acesso::listar_equipe).post(acesso::criar_usuario))
        .route("/api/usuarios/{id}", patch(acesso::alterar_ativo))
        .route("/api/auditoria", get(acesso::listar_auditoria))
        .route("/api/clientes/{id}", delete(excluir_cliente).patch(editar_cliente))
        .route("/api/clientes/{id}/exportar", get(exportar_cliente))
        .route("/api/clientes/{id}/exclusao", get(antes_de_excluir))
        // rota, e não `fallback`: o do front-end passaria por cima e responderia 200 com o index.html
        .route("/api/{*resto}", axum::routing::any(|| async { ErroApi::nao_encontrado("rota não encontrada") }))
        .layer(DefaultBodyLimit::max(25 * 1024 * 1024))
        .layer(axum::middleware::from_fn_with_state(estado.clone(), acesso::autorizar))
        .with_state(estado);

    let mut app = Router::new().merge(api);
    if let Some(dist) = pasta_frontend() {
        tracing::info!("servindo o front-end de {}", dist.display());
        let index = dist.join("index.html");
        app = app.fallback_service(ServeDir::new(&dist).fallback(ServeFile::new(index)));
    }
    let app = app.layer(axum::middleware::from_fn(cache_estatico)).layer(axum::middleware::from_fn(cabecalhos_de_seguranca)).layer(CompressionLayer::new());
    // CORS: o front-end é servido daqui (ou pelo proxy do Vite), da mesma origem. Outra origem
    // só se for listada em CORS_ORIGENS (separadas por vírgula).
    let app = match cors_do_ambiente() {
        Some(cors) => app.layer(cors),
        None => app,
    };
    app.layer(TraceLayer::new_for_http())
        // um pânico numa rota vira 500 com JSON (e vai para o log), em vez de derrubar a conexão
        .layer(tower_http::catch_panic::CatchPanicLayer::custom(resposta_ao_panico))
}

fn cors_do_ambiente() -> Option<CorsLayer> {
    let origens: Vec<axum::http::HeaderValue> =
        std::env::var("CORS_ORIGENS").unwrap_or_default().split(',').map(str::trim).filter(|o| !o.is_empty()).filter_map(|o| o.parse().ok()).collect();
    (!origens.is_empty()).then(|| {
        CorsLayer::new()
            .allow_origin(origens)
            .allow_methods([axum::http::Method::GET, axum::http::Method::POST, axum::http::Method::PUT, axum::http::Method::PATCH, axum::http::Method::DELETE])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
    })
}

/// Política de conteúdo das telas: só scripts daqui (e o motor em WebAssembly), nada de ser
/// aberto dentro de outro site. O assistente da versão no navegador fala direto com a Anthropic.
const CSP_TELAS: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' https://api.anthropic.com; worker-src 'self' blob:; \
object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

/// Cabeçalhos de segurança em toda resposta (tipo, moldura, referência, política de conteúdo).
/// HSTS quando o endereço público (`APP_URL`) é https.
async fn cabecalhos_de_seguranca(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    use axum::http::HeaderValue;
    let api = req.uri().path().starts_with("/api/") || req.uri().path() == "/mcp";
    let mut resposta = next.run(req).await;
    let h = resposta.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert("permissions-policy", HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=()"));
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        let csp = if api { "default-src 'none'; frame-ancestors 'none'" } else { CSP_TELAS };
        h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(csp));
    }
    static HTTPS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *HTTPS.get_or_init(|| crate::contas::app_url().starts_with("https://")) {
        h.insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static("max-age=31536000; includeSubDomains"));
    }
    resposta
}

/// Arquivos de `/assets/` têm o hash no nome: o navegador guarda por um ano. O `index.html`
/// é sempre revalidado, para uma versão nova chegar na hora.
async fn cache_estatico(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    let caminho = req.uri().path().to_owned();
    let mut resposta = next.run(req).await;
    if caminho.starts_with("/api/") || !resposta.status().is_success() {
        return resposta;
    }
    let valor = if caminho.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    resposta.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static(valor));
    resposta
}

/// Front-end compilado (`frontend/dist`), se existir.
fn pasta_frontend() -> Option<PathBuf> {
    let candidatos = [
        std::env::var("FRONTEND_DIST").ok().map(PathBuf::from),
        Some(PathBuf::from("../frontend/dist")),
        Some(PathBuf::from("frontend/dist")),
    ];
    candidatos.into_iter().flatten().find(|p| p.join("index.html").exists())
}

async fn saude(State(e): State<AppEstado>) -> Json<Value> {
    let configurada = e.ia.is_some();
    Json(json!({
        "ok": true,
        "acesso_configurado": crate::acesso::ha_usuarios(&e.pool).await.unwrap_or(true),
        "cadastro_aberto": crate::contas::cadastro_aberto(),
        "exige_2fa_socio": crate::contas::exigir_2fa_socio(),
        "ia_configurada": configurada,
        "modelo": e.ia.as_ref().map(|i| i.modelo.clone()).unwrap_or_else(ia::modelo_configurado),
    }))
}

async fn listar_clientes(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Resultado<Vec<pipeline::Cliente>> {
    let visiveis = acesso::clientes_visiveis(&e.pool, &u).await?;
    Ok(Json(pipeline::listar_clientes(&e.pool).await?.into_iter().filter(|c| visiveis.contains(&c.id)).collect()))
}

async fn atribuir_escritorio(pool: &sqlx::SqlitePool, cliente: i64, escritorio: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE clientes SET escritorio_id = ? WHERE id = ?").bind(escritorio).bind(cliente).execute(pool).await?;
    Ok(())
}

#[derive(Deserialize)]
struct NovoCliente {
    nome: String,
    cnpj: Option<String>,
    regime_tributario: Option<String>,
    segmento: Option<String>,
    /// AAAA-MM-DD, opcional.
    data_abertura: Option<String>,
}

async fn criar_cliente(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Json(c): Json<NovoCliente>,
) -> Result<(StatusCode, Json<pipeline::Cliente>), ErroApi> {
    // a data é conferida antes, para não criar o cliente e depois recusar
    let abertura = c.data_abertura.as_deref().map(dados::cadastro::validar_data).transpose()?.flatten();
    let mut cli = pipeline::criar_cliente(&e.pool, &c.nome, c.cnpj.as_deref(), c.regime_tributario.as_deref(), c.segmento.as_deref()).await?;
    atribuir_escritorio(&e.pool, cli.id, u.escritorio_id).await?;
    if let Some(d) = abertura {
        // cliente novo: sem nota nem mês aprovado, a edição grava direto
        let edicao = dados::cadastro::Edicao { data_abertura: Some(d), ..Default::default() };
        if let dados::cadastro::Resultado::Salvo { cliente, .. } = dados::cadastro::editar(&e.pool, cli.id, &edicao, true).await? {
            cli = cliente;
        }
    }
    Ok((StatusCode::CREATED, Json(cli)))
}

/// Campo ausente não muda; texto vazio apaga (menos o nome).
#[derive(Deserialize)]
struct EdicaoCliente {
    nome: Option<String>,
    cnpj: Option<String>,
    regime_tributario: Option<String>,
    segmento: Option<String>,
    data_abertura: Option<String>,
    /// Quem edita viu o efeito nas notas e nos meses aprovados.
    #[serde(default)]
    confirmar: bool,
}

/// `PATCH /api/clientes/:id`: sócio e analista do escritório (ver `acesso::permitido`). Troca que
/// afeta nota já lida ou mês aprovado volta 409 com o `efeito`, sem gravar, até vir `confirmar`.
async fn editar_cliente(State(e): State<AppEstado>, Path(id): Path<i64>, Json(c): Json<EdicaoCliente>) -> Result<Response, ErroApi> {
    let edicao = dados::cadastro::Edicao { nome: c.nome, cnpj: c.cnpj, regime_tributario: c.regime_tributario, segmento: c.segmento, data_abertura: c.data_abertura };
    Ok(match dados::cadastro::editar(&e.pool, id, &edicao, c.confirmar).await? {
        dados::cadastro::Resultado::Confirmar(efeito) => {
            let erro = "a troca muda notas já lidas ou contas de meses aprovados; confirme para salvar";
            (StatusCode::CONFLICT, Json(json!({"erro": erro, "efeito": efeito}))).into_response()
        }
        dados::cadastro::Resultado::Salvo { cliente, detalhe } => {
            let mut r = Json(cliente).into_response();
            r.extensions_mut().insert(acesso::DetalheAuditoria(detalhe));
            r
        }
    })
}

#[derive(Deserialize)]
struct PedidoDemo {
    /// `?carteira=ampliada` carrega 16 empresas em vez de 4.
    carteira: Option<String>,
}

async fn demo(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(p): Query<PedidoDemo>) -> Resultado<Value> {
    let clientes = if p.carteira.as_deref() == Some("ampliada") {
        dados::demo::carregar_demo_ampliada(&e.pool, &e.cofre).await?
    } else {
        dados::demo::carregar_demo(&e.pool, &e.cofre).await?
    };
    for c in &clientes {
        atribuir_escritorio(&e.pool, c.id, u.escritorio_id).await?;
    }
    Ok(Json(json!({"clientes": clientes})))
}

#[derive(Deserialize)]
struct FiltroCompetencia {
    competencia: Option<String>,
}

async fn resumo(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    Query(f): Query<FiltroCompetencia>,
) -> Resultado<dados::metricas::Resumo> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = f.competencia.filter(|c| !c.trim().is_empty());
    if let Some(c) = &competencia
        && dados::util::parse_competencia(c).is_none() {
            return Err(ErroApi::requisicao("competência inválida; use AAAA-MM"));
        }
    Ok(Json(dados::metricas::resumo(&e.pool, id, competencia).await?))
}

/// Leitura rápida de FP&A (orçado x realizado, projeção, indicadores, insights).
async fn fpa(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    Query(f): Query<FiltroCompetencia>,
) -> Resultado<dados::fpa::LeituraFpa> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = match f.competencia.filter(|c| !c.trim().is_empty()) {
        Some(c) if dados::util::parse_competencia(&c).is_none() => return Err(ErroApi::requisicao("competência inválida; use AAAA-MM")),
        Some(c) => c,
        None => dados::metricas::competencia_padrao(&e.pool, id).await?,
    };
    Ok(Json(dados::fpa::leitura(&e.pool, id, &competencia).await?))
}

#[derive(Deserialize)]
struct NovoOrcamento {
    competencia: String,
    linhas: Vec<dados::fpa::LinhaOrcamentoEntrada>,
}

/// Grava (substitui) o orçamento de um mês e devolve a leitura de FP&A atualizada.
async fn salvar_orcamento(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    Json(o): Json<NovoOrcamento>,
) -> Resultado<dados::fpa::LeituraFpa> {
    exigir_cliente(&e.pool, id).await?;
    dados::fpa::salvar_orcamento(&e.pool, id, &o.competencia, &o.linhas).await.map_err(ErroApi::requisicao)?;
    Ok(Json(dados::fpa::leitura(&e.pool, id, &o.competencia).await?))
}

async fn catalogo() -> Json<Vec<fontes::Plugin>> {
    Json(fontes::catalogo())
}

async fn listar_fontes(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Vec<pipeline::Fonte>> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(pipeline::listar_fontes(&e.pool, id).await?))
}

#[derive(Deserialize)]
struct NovaFonte {
    tipo: String,
    #[serde(default)]
    nome: String,
    config: Option<Value>,
}

async fn criar_fonte(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    Json(f): Json<NovaFonte>,
) -> Result<(StatusCode, Json<pipeline::Fonte>), ErroApi> {
    if let Some(c) = &f.config {
        fontes::http::conferir_enderecos(c).map_err(ErroApi::requisicao)?;
    }
    let fonte = pipeline::criar_fonte(&e.pool, &e.cofre, id, &f.tipo, &f.nome, f.config.as_ref()).await?;
    Ok((StatusCode::CREATED, Json(fonte)))
}

#[derive(Deserialize, Default)]
struct Periodo {
    de: Option<NaiveDate>,
    ate: Option<NaiveDate>,
}

async fn sincronizar(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    corpo: Option<Json<Periodo>>,
) -> Resultado<pipeline::Ingestao> {
    let fonte = pipeline::obter_fonte(&e.pool, id).await?.ok_or_else(|| ErroApi::nao_encontrado("fonte não encontrada"))?;
    let plugin = fontes::plugin(&fonte.tipo).ok_or_else(|| ErroApi::requisicao("tipo de fonte desconhecido"))?;
    if plugin.modo != "api" {
        return Err(ErroApi::requisicao("fontes de arquivo são atualizadas enviando um novo arquivo"));
    }
    let p = corpo.map(|Json(p)| p).unwrap_or_default();
    let hoje = Local::now().date_naive();
    let ate = p.ate.unwrap_or(hoje);
    let de = p.de.unwrap_or(ate - Duration::days(90));
    if de > ate {
        return Err(ErroApi::requisicao("'de' deve ser anterior a 'ate'"));
    }
    Ok(Json(pipeline::ingerir(&e.pool, &e.cofre, id, Entrada::Periodo { de, ate, cadastros: true }).await?))
}

#[derive(Deserialize)]
struct Agendamento {
    agendamento: String,
}

async fn definir_agendamento(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    Json(a): Json<Agendamento>,
) -> Resultado<pipeline::Fonte> {
    Ok(Json(dados::agenda::definir(&e.pool, id, &a.agendamento).await?))
}

async fn saude_fontes(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Vec<dados::agenda::SaudeFonte>> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::agenda::saude(&e.pool, id, dados::agenda::agora()).await?))
}

async fn reprocessar(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<pipeline::Ingestao> {
    Ok(Json(pipeline::reprocessar(&e.pool, id).await?))
}

/// A API do ERP mudou e o escritório confirma que é esperado: a referência do contrato recomeça
/// e o último envio guardado na camada bruta é aplicado.
async fn aceitar_contrato(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<pipeline::Ingestao> {
    if !dados::contrato::aceitar_mudanca(&e.pool, id).await? {
        return Err(ErroApi::nao_encontrado("fonte não encontrada"));
    }
    Ok(Json(pipeline::reprocessar(&e.pool, id).await?))
}

/// Vários XML num pedido só, ou um .zip com o mês inteiro.
const MAX_ENVIO_NOTAS: usize = 60 * 1024 * 1024;

async fn enviar_arquivo(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    mut multipart: Multipart,
) -> Resultado<pipeline::Ingestao> {
    exigir_cliente(&e.pool, id).await?;
    let mut arquivos: Vec<(String, Vec<u8>)> = Vec::new();
    let mut tipo: Option<String> = None;
    while let Some(campo) = multipart.next_field().await.map_err(|err| ErroApi::requisicao(format!("multipart inválido: {err}")))? {
        match campo.name() {
            Some("arquivo") => {
                let nome = campo.file_name().unwrap_or("arquivo").to_string();
                let bytes = campo.bytes().await.map_err(|err| ErroApi::requisicao(format!("falha ao ler o arquivo: {err}")))?;
                arquivos.push((nome, bytes.to_vec()));
            }
            Some("tipo") => {
                let t = campo.text().await.unwrap_or_default();
                if !t.trim().is_empty() {
                    tipo = Some(t.trim().to_string());
                }
            }
            _ => {}
        }
    }
    if arquivos.is_empty() {
        return Err(ErroApi::requisicao("envie o arquivo no campo 'arquivo'"));
    }
    if arquivos.iter().all(|(_, b)| b.is_empty()) {
        return Err(ErroApi::requisicao("arquivo vazio"));
    }
    let tipo = match tipo {
        Some(t) => t,
        None => fontes::detectar_tipo_arquivo(&arquivos[0].0)
            .ok_or_else(|| ErroApi::requisicao("extensão não reconhecida; use .csv, .xlsx, .ofx, .xml ou .zip de notas (ou informe 'tipo')"))?
            .to_string(),
    };
    if arquivos.len() > 1 && tipo != "nfe_xml" {
        return Err(ErroApi::requisicao("vários arquivos num envio só valem para notas fiscais; envie os outros um por vez"));
    }
    let entrada = if arquivos.len() == 1 {
        let (nome, bytes) = arquivos.remove(0);
        Entrada::Arquivo { nome, bytes }
    } else {
        Entrada::Arquivos { arquivos }
    };
    Ok(Json(ingerir_arquivo(&e, id, &tipo, entrada).await?))
}

/// Arquivo de layout fixo do cliente (extrato OFX, XML de nota) pelo caminho de sempre: a fonte de
/// arquivo do tipo e o pipeline. É o mesmo do envio pela tela e do extrato que chega por e-mail.
pub(crate) async fn ingerir_arquivo(e: &AppEstado, cliente_id: i64, tipo: &str, entrada: Entrada) -> Result<pipeline::Ingestao, ErroApi> {
    let plugin = fontes::plugin(tipo).ok_or_else(|| ErroApi::requisicao(format!("tipo de fonte desconhecido: {tipo}")))?;
    if plugin.modo != "arquivo" {
        return Err(ErroApi::requisicao(format!("{} é uma fonte de API, não de arquivo", plugin.nome)));
    }
    let fonte = pipeline::fonte_de_arquivo(&e.pool, &e.cofre, cliente_id, tipo, plugin.nome).await?;
    Ok(pipeline::ingerir(&e.pool, &e.cofre, fonte.id, entrada).await?)
}

/// Notas fiscais × receita lançada no mês (padrão: a última competência com movimento).
async fn notas_do_mes(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroCompetencia>) -> Resultado<dados::notas::NotasDoMes> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    Ok(Json(dados::notas::do_mes(&e.pool, id, &comp).await?.ok_or_else(|| ErroApi::requisicao("competência inválida; use AAAA-MM"))?))
}

// ---------- duplicidade entre fontes ----------

impl From<dados::checklist::ErroChecklist> for ErroApi {
    fn from(e: dados::checklist::ErroChecklist) -> Self {
        match e {
            dados::checklist::ErroChecklist::Invalido(m) => ErroApi::requisicao(m),
            dados::checklist::ErroChecklist::NaoEncontrado => ErroApi::nao_encontrado("item do checklist não encontrado"),
            dados::checklist::ErroChecklist::Banco(b) => b.into(),
        }
    }
}

// ---------- papéis de trabalho ----------

impl From<dados::papeis::ErroPapel> for ErroApi {
    fn from(e: dados::papeis::ErroPapel) -> Self {
        match e {
            dados::papeis::ErroPapel::Invalido(m) => ErroApi::requisicao(m),
            dados::papeis::ErroPapel::NaoEncontrado => ErroApi::nao_encontrado("conta sem papel de trabalho neste mês"),
            dados::papeis::ErroPapel::Banco(b) => b.into(),
        }
    }
}

async fn papeis_listar(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroChecklist>) -> Resultado<Value> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_checklist(f.competencia)?;
    let papeis = dados::papeis::listar(&e.pool, id, &comp).await?.ok_or_else(|| ErroApi::nao_encontrado("cliente não encontrado"))?;
    let totais = dados::papeis::totais(&papeis);
    Ok(Json(json!({"competencia": comp, "papeis": papeis, "totais": totais})))
}

async fn papel_detalhe(State(e): State<AppEstado>, Path((id, conta)): Path<(i64, String)>, Query(f): Query<FiltroChecklist>) -> Resultado<dados::papeis::Detalhe> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_checklist(f.competencia)?;
    Ok(Json(dados::papeis::detalhe(&e.pool, id, &comp, &conta).await?))
}

#[derive(Deserialize)]
struct PedidoPapel {
    competencia: Option<String>,
    #[serde(flatten)]
    edicao: dados::papeis::Edicao,
}

async fn papel_editar(State(e): State<AppEstado>, Path((id, conta)): Path<(i64, String)>, Json(p): Json<PedidoPapel>) -> Resultado<dados::papeis::Detalhe> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_checklist(p.competencia)?;
    dados::papeis::editar(&e.pool, id, &comp, &conta, &p.edicao).await?;
    Ok(Json(dados::papeis::detalhe(&e.pool, id, &comp, &conta).await?))
}

#[derive(Deserialize)]
struct PedidoItemPapel {
    competencia: Option<String>,
    descricao: String,
    centavos: i64,
}

async fn papel_item(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path((id, conta)): Path<(i64, String)>,
    Json(p): Json<PedidoItemPapel>,
) -> Result<(StatusCode, Json<dados::papeis::Detalhe>), ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_checklist(p.competencia)?;
    dados::papeis::adicionar_item(&e.pool, id, &comp, &conta, &p.descricao, p.centavos, &u.nome, Local::now().naive_local()).await?;
    Ok((StatusCode::CREATED, Json(dados::papeis::detalhe(&e.pool, id, &comp, &conta).await?)))
}

async fn papel_remover_item(
    State(e): State<AppEstado>,
    Path((id, conta, item)): Path<(i64, String, i64)>,
    Query(f): Query<FiltroChecklist>,
) -> Resultado<dados::papeis::Detalhe> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_checklist(f.competencia)?;
    dados::papeis::remover_item(&e.pool, id, &comp, &conta, item).await?;
    Ok(Json(dados::papeis::detalhe(&e.pool, id, &comp, &conta).await?))
}

#[derive(Deserialize)]
struct PedidoAssinatura {
    competencia: Option<String>,
    /// preparar | revisar | reabrir
    acao: String,
}

async fn papel_assinar(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path((id, conta)): Path<(i64, String)>,
    Json(p): Json<PedidoAssinatura>,
) -> Resultado<dados::papeis::Detalhe> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_checklist(p.competencia)?;
    dados::papeis::assinar(&e.pool, id, &comp, &conta, &p.acao, &u.nome, Local::now().naive_local()).await?;
    Ok(Json(dados::papeis::detalhe(&e.pool, id, &comp, &conta).await?))
}

// ---------- checklist de fechamento ----------

#[derive(Deserialize)]
pub(crate) struct FiltroChecklist {
    pub(crate) competencia: Option<String>,
}

/// Competência pedida, ou o mês que o escritório está fechando agora.
pub(crate) fn competencia_checklist(c: Option<String>) -> Result<String, ErroApi> {
    match c.filter(|c| !c.trim().is_empty()) {
        Some(c) if dados::util::parse_competencia(&c).is_none() => Err(ErroApi::requisicao("competência inválida; use AAAA-MM")),
        Some(c) => Ok(c),
        None => Ok(ia::fila::competencia_a_fechar(Local::now().date_naive())),
    }
}

async fn checklist_cliente(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroChecklist>) -> Resultado<dados::checklist::Checklist> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_checklist(f.competencia)?;
    Ok(Json(dados::checklist::obter(&e.pool, id, &comp, Local::now().naive_local()).await?))
}

#[derive(Deserialize)]
struct PedidoAvulso {
    competencia: Option<String>,
    titulo: String,
    prazo: Option<String>,
}

async fn checklist_avulso(State(e): State<AppEstado>, Path(id): Path<i64>, Json(p): Json<PedidoAvulso>) -> Result<(StatusCode, Json<dados::checklist::Checklist>), ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let comp = competencia_checklist(p.competencia)?;
    dados::checklist::criar_avulso(&e.pool, id, &comp, &p.titulo, p.prazo.as_deref()).await?;
    Ok((StatusCode::CREATED, Json(dados::checklist::obter(&e.pool, id, &comp, Local::now().naive_local()).await?)))
}

/// Muda um item e devolve o checklist do mês inteiro (o progresso muda junto).
async fn checklist_alterar(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path((id, item)): Path<(i64, i64)>,
    Json(a): Json<dados::checklist::Alteracao>,
) -> Resultado<dados::checklist::Checklist> {
    exigir_cliente(&e.pool, id).await?;
    let agora = Local::now().naive_local();
    dados::checklist::alterar(&e.pool, id, item, &a, &u.nome, agora).await?;
    let comp: String = sqlx::query_scalar("SELECT competencia FROM checklist_itens WHERE id = ?").bind(item).fetch_one(&e.pool).await?;
    Ok(Json(dados::checklist::obter(&e.pool, id, &comp, agora).await?))
}

async fn checklist_remover(State(e): State<AppEstado>, Path((id, item)): Path<(i64, i64)>) -> Result<StatusCode, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    dados::checklist::remover_avulso(&e.pool, id, item).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// O mês de toda a carteira: quanto falta em cada cliente.
async fn checklist_carteira(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(f): Query<FiltroChecklist>) -> Resultado<Value> {
    let comp = competencia_checklist(f.competencia)?;
    let visiveis = acesso::clientes_visiveis(&e.pool, &u).await?;
    let clientes = dados::checklist::carteira(&e.pool, &visiveis, &comp, Local::now().naive_local()).await?;
    Ok(Json(json!({"competencia": comp, "clientes": clientes})))
}

async fn checklist_modelo(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Resultado<Value> {
    let itens = dados::checklist::modelo(&e.pool, u.escritorio_id).await?;
    let automaticas: Vec<Value> = dados::checklist::AUTOMATICAS.iter().map(|(k, t, d, du)| json!({"chave": k, "titulo": t, "descricao": d, "dia_util": du})).collect();
    Ok(Json(json!({"itens": itens, "automaticas": automaticas})))
}

#[derive(Deserialize)]
struct PedidoModelo {
    itens: Vec<dados::checklist::ItemModelo>,
}

async fn checklist_salvar_modelo(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(p): Json<PedidoModelo>) -> Resultado<Value> {
    let itens = dados::checklist::salvar_modelo(&e.pool, u.escritorio_id, &p.itens).await?;
    let automaticas: Vec<Value> = dados::checklist::AUTOMATICAS.iter().map(|(k, t, d, du)| json!({"chave": k, "titulo": t, "descricao": d, "dia_util": du})).collect();
    Ok(Json(json!({"itens": itens, "automaticas": automaticas})))
}

impl From<dados::duplicidades::ErroDuplicidade> for ErroApi {
    fn from(e: dados::duplicidades::ErroDuplicidade) -> Self {
        match e {
            dados::duplicidades::ErroDuplicidade::Invalido(m) => ErroApi::requisicao(m),
            dados::duplicidades::ErroDuplicidade::Banco(b) => b.into(),
        }
    }
}

async fn listar_duplicidades(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Value> {
    exigir_cliente(&e.pool, id).await?;
    let pares = dados::duplicidades::listar(&e.pool, id, 200).await?;
    let decisoes = dados::duplicidades::decisoes(&e.pool, id).await?;
    Ok(Json(json!({"pares": pares, "decisoes": decisoes, "dias_de_tolerancia": dados::duplicidades::DIAS_DE_TOLERANCIA})))
}

#[derive(Deserialize)]
struct PedidoDuplicidade {
    /// "É duplicado": este sai dos cálculos…
    ignorar: Option<i64>,
    /// …e este fica.
    manter: Option<i64>,
    /// "Não é duplicado": os dois ficam.
    manter_ambos: Option<[i64; 2]>,
}

async fn decidir_duplicidade(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    Extension(u): Extension<Usuario>,
    Json(p): Json<PedidoDuplicidade>,
) -> Result<StatusCode, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    match (p.ignorar, p.manter, p.manter_ambos) {
        (Some(i), Some(m), None) => dados::duplicidades::ignorar(&e.pool, id, i, m, &u.email).await?,
        (None, None, Some([a, b])) => dados::duplicidades::manter_ambos(&e.pool, id, a, b, &u.email).await?,
        _ => return Err(ErroApi::requisicao("envie {ignorar, manter} ou {manter_ambos: [a, b]}")),
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn desfazer_duplicidade(State(e): State<AppEstado>, Path((id, decisao)): Path<(i64, i64)>) -> Result<StatusCode, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    dados::duplicidades::desfazer(&e.pool, id, decisao).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- conferência de qualidade dos dados ----------

/// GET: a última conferência (calcula na hora se nunca rodou).
async fn ver_conferencia(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<dados::conferencia::Conferencia> {
    exigir_cliente(&e.pool, id).await?;
    let c = dados::conferencia::ultima(&e.pool, id).await?;
    if c.calculado_em.is_some() {
        return Ok(Json(c));
    }
    dados::conferencia::rodar(&e.pool, id).await?;
    Ok(Json(dados::conferencia::ultima(&e.pool, id).await?))
}

/// POST: confere de novo agora.
async fn rodar_conferencia(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<dados::conferencia::Conferencia> {
    exigir_cliente(&e.pool, id).await?;
    dados::conferencia::rodar(&e.pool, id).await?;
    Ok(Json(dados::conferencia::ultima(&e.pool, id).await?))
}

#[derive(Deserialize)]
struct PedidoSaldoInicial {
    valor: f64,
    /// AAAA-MM-DD; sem data, a véspera do primeiro movimento da conta.
    data: Option<String>,
}

/// PUT: saldo inicial da conta (a sugestão do extrato ou um valor informado); confere de novo.
async fn definir_saldo_inicial(
    State(e): State<AppEstado>,
    Path((id, conta)): Path<(i64, i64)>,
    Json(p): Json<PedidoSaldoInicial>,
) -> Resultado<dados::conferencia::Conferencia> {
    exigir_cliente(&e.pool, id).await?;
    if !p.valor.is_finite() || p.valor.abs() > 1e12 {
        return Err(ErroApi::requisicao("valor inválido"));
    }
    if let Some(d) = &p.data
        && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_err()
    {
        return Err(ErroApi::requisicao("data inválida; use AAAA-MM-DD"));
    }
    if !dados::conferencia::definir_saldo_inicial(&e.pool, id, conta, p.valor, p.data.as_deref()).await? {
        return Err(ErroApi::nao_encontrado("conta bancária não encontrada"));
    }
    dados::conferencia::rodar(&e.pool, id).await?;
    Ok(Json(dados::conferencia::ultima(&e.pool, id).await?))
}

// ---------- exclusões na origem ----------

impl From<dados::exclusoes::ErroExclusao> for ErroApi {
    fn from(e: dados::exclusoes::ErroExclusao) -> Self {
        match e {
            dados::exclusoes::ErroExclusao::NaoEncontrada => ErroApi::nao_encontrado("exclusão não encontrada"),
            dados::exclusoes::ErroExclusao::Estado(m) => ErroApi::requisicao(m),
            dados::exclusoes::ErroExclusao::Banco(b) => b.into(),
        }
    }
}

async fn listar_exclusoes(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Value> {
    exigir_cliente(&e.pool, id).await?;
    let itens = dados::exclusoes::listar(&e.pool, id).await?;
    Ok(Json(json!({
        "itens": itens,
        "freio": {"fracao": dados::exclusoes::FRACAO_FREIO, "minimo": dados::exclusoes::MINIMO_FREIO},
    })))
}

#[derive(Deserialize)]
struct PedidoAplicarExclusoes {
    ingestao_id: i64,
}

/// POST: o escritório conferiu as suspensas de uma leitura e confirma que foram excluídas.
async fn aplicar_exclusoes(State(e): State<AppEstado>, Path(id): Path<i64>, Json(p): Json<PedidoAplicarExclusoes>) -> Resultado<Value> {
    exigir_cliente(&e.pool, id).await?;
    let n = dados::exclusoes::aplicar_suspensas(&e.pool, id, p.ingestao_id).await?;
    Ok(Json(json!({"aplicadas": n})))
}

/// DELETE: "não foi excluído" — o lançamento volta com o status anterior.
async fn desfazer_exclusao(
    State(e): State<AppEstado>,
    Path((id, exclusao)): Path<(i64, i64)>,
    Extension(u): Extension<Usuario>,
) -> Result<StatusCode, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    dados::exclusoes::desfazer(&e.pool, id, exclusao, &u.email).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn listar_ingestoes(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Vec<pipeline::Ingestao>> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(pipeline::listar_ingestoes(&e.pool, id).await?))
}

#[derive(Deserialize)]
struct PedidoFechamento {
    competencia: String,
    /// O contador confirma que a empresa ficou sem movimento (só conta para um cliente, não no lote).
    #[serde(default)]
    sem_movimento: bool,
}

async fn gerar_fechamento(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    Json(p): Json<PedidoFechamento>,
) -> Result<Json<ia::fechamento::Fechamento>, ia::fechamento::Recusa> {
    Ok(Json(ia::fechamento::gerar(&e.pool, e.ia.as_ref(), id, p.competencia.trim(), p.sem_movimento).await?))
}

/// O que falta no mês, para mostrar antes de aprovar.
async fn pendencias_do_mes(State(e): State<AppEstado>, Path((id, competencia)): Path<(i64, String)>) -> Resultado<dados::aprovacao::Pendencias> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::aprovacao::pendencias(&e.pool, id, &competencia, dados::agenda::agora()).await?))
}

/// O topo do rascunho: o que o sistema decidiu, o que supôs e o maior valor que pede decisão.
async fn resumo_da_revisao(State(e): State<AppEstado>, Path((id, competencia)): Path<(i64, String)>) -> Resultado<dados::revisao::Resumo> {
    exigir_cliente(&e.pool, id).await?;
    if dados::util::parse_competencia(&competencia).is_none() {
        return Err(ErroApi::requisicao("competência inválida; use AAAA-MM"));
    }
    Ok(Json(dados::revisao::resumo(&e.pool, id, &competencia, dados::agenda::agora()).await?))
}

async fn listar_fechamentos(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path(id): Path<i64>,
) -> Resultado<Vec<ia::fechamento::Fechamento>> {
    exigir_cliente(&e.pool, id).await?;
    // o cliente final só vê o número oficial: fechamentos revisados pelo escritório
    Ok(Json(ia::fechamento::listar_filtrado(&e.pool, id, u.e_cliente()).await?))
}

#[derive(Deserialize, Default)]
struct PedidoRevisao {
    nota: Option<String>,
    /// Minutos que o revisor gastou (opcional): mede o piloto.
    minutos: Option<i64>,
    /// Viu o que falta (checklist, contas sem grupo) e aprova assim mesmo.
    #[serde(default)]
    confirmar_pendencias: bool,
    /// `versao` do fechamento que estava na tela.
    versao: Option<String>,
}

#[derive(Serialize)]
struct FechamentoRevisado {
    #[serde(flatten)]
    fechamento: ia::fechamento::Fechamento,
    /// Avisos por e-mail enfileirados para os acessos de cliente da empresa.
    avisos_enfileirados: usize,
    /// Há enviador de e-mail ligado? Sem ele, os avisos ficam na fila e não saem.
    email_ligado: bool,
}

async fn revisar_fechamento(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path((id, competencia)): Path<(i64, String)>,
    corpo: Option<Json<PedidoRevisao>>,
) -> Result<Json<FechamentoRevisado>, ia::fechamento::Recusa> {
    exigir_cliente(&e.pool, id).await?;
    let PedidoRevisao { nota, minutos, confirmar_pendencias, versao } = corpo.map(|Json(p)| p).unwrap_or_default();
    if minutos.is_some_and(|m| !(1..=600).contains(&m)) {
        return Err(ErroApi::requisicao("minutos de revisão entre 1 e 600").into());
    }
    let fechamento = ia::fechamento::definir_revisao(&e.pool, id, &competencia, Some(ia::fechamento::Aprovacao { usuario: &u, nota: nota.as_deref(), confirmar_pendencias, vista: versao.as_deref() })).await?;
    sqlx::query("UPDATE fechamentos SET minutos_revisao = ? WHERE cliente_id = ? AND competencia = ?")
        .bind(minutos)
        .bind(id)
        .bind(&competencia)
        .execute(&e.pool)
        .await?;
    let avisos_enfileirados = dados::avisos::fechamento_revisado(&e.pool, id, &competencia, &u.escritorio).await?;
    Ok(Json(FechamentoRevisado { fechamento, avisos_enfileirados, email_ligado: envio_ligado().0 }))
}

#[derive(Deserialize)]
struct FiltroFila {
    competencia: Option<String>,
}

/// Fila de revisão do mês: situação do fechamento de cada cliente visível.
async fn fila_fechamentos(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(f): Query<FiltroFila>) -> Resultado<Value> {
    let competencia = f.competencia.unwrap_or_else(|| ia::fila::competencia_a_fechar(Local::now().date_naive()));
    let visiveis = acesso::clientes_visiveis(&e.pool, &u).await?;
    let itens = ia::fila::fila(&e.pool, &visiveis, &competencia).await?;
    Ok(Json(json!({"competencia": competencia, "itens": itens})))
}

/// Gera os rascunhos de todos os clientes do escritório (em segundo plano).
async fn gerar_lote(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(p): Json<PedidoFechamento>) -> Result<(StatusCode, Json<ia::fila::Lote>), ErroApi> {
    let competencia = p.competencia.trim().to_string();
    let Some(lote) = ia::fila::criar_lote(&e.pool, u.escritorio_id, &competencia, "manual", Some(&u.nome)).await? else {
        return Err(ErroApi { status: StatusCode::CONFLICT, mensagem: format!("já há uma geração em andamento para {competencia}") });
    };
    let estado = e.clone();
    let escritorio = u.escritorio_id;
    let comp = competencia.clone();
    tokio::spawn(async move {
        if let Err(err) = ia::fila::executar_lote(estado, escritorio, lote, comp).await {
            tracing::error!("lote de fechamentos {lote}: {err}");
        }
    });
    let l = ia::fila::obter_lote(&e.pool, u.escritorio_id, lote).await?.ok_or_else(|| ErroApi::interno("lote sumiu"))?;
    Ok((StatusCode::ACCEPTED, Json(l)))
}

async fn listar_lotes(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Resultado<Vec<ia::fila::Lote>> {
    Ok(Json(ia::fila::listar_lotes(&e.pool, u.escritorio_id).await?))
}

async fn obter_lote(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(lote): Path<i64>) -> Resultado<ia::fila::Lote> {
    Ok(Json(ia::fila::obter_lote(&e.pool, u.escritorio_id, lote).await?.ok_or_else(|| ErroApi::nao_encontrado("lote não encontrado"))?))
}

async fn obter_configuracao(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Resultado<ia::fila::Configuracao> {
    Ok(Json(ia::fila::configuracao(&e.pool, u.escritorio_id).await?))
}

async fn salvar_configuracao(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Json(c): Json<ia::fila::Configuracao>) -> Resultado<ia::fila::Configuracao> {
    Ok(Json(ia::fila::salvar_configuracao(&e.pool, u.escritorio_id, &c).await?))
}

/// Edita o texto do rascunho (os números continuam os do motor).
async fn editar_explicacao(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path((id, competencia)): Path<(i64, String)>,
    Json(nova): Json<ia::fechamento::Explicacao>,
) -> Resultado<ia::fechamento::Fechamento> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(ia::fila::editar(&e.pool, id, &competencia, (u.id, &u.nome), nova).await?))
}

async fn listar_edicoes(State(e): State<AppEstado>, Path((id, competencia)): Path<(i64, String)>) -> Resultado<Vec<ia::fila::Edicao>> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(ia::fila::edicoes(&e.pool, id, &competencia).await?))
}

async fn sugestoes_categoria(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Vec<dados::higiene::SugestaoCategoria>> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::higiene::sugestoes_categoria(&e.pool, id, 300).await?))
}

#[derive(Deserialize)]
struct PedidoAceite {
    itens: Vec<dados::higiene::Aceite>,
}

/// Aplica as categorias aceitas pelo escritório (marcadas como manuais).
async fn aceitar_categorias(State(e): State<AppEstado>, Path(id): Path<i64>, Json(p): Json<PedidoAceite>) -> Resultado<Value> {
    exigir_cliente(&e.pool, id).await?;
    if p.itens.len() > 1000 {
        return Err(ErroApi::requisicao("no máximo 1000 lançamentos por vez"));
    }
    let n = dados::higiene::aplicar_categorias(&e.pool, id, &p.itens).await?;
    Ok(Json(json!({"aplicados": n})))
}

async fn sugestoes_conciliacao(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Vec<dados::higiene::SugestaoConciliacao>> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::higiene::sugestoes_conciliacao(&e.pool, id, 100).await?))
}

// ---------- número com recibo, ponte, Simples e simulação ----------

pub(crate) async fn competencia_ou_padrao(pool: &SqlitePool, id: i64, c: Option<String>) -> Result<String, ErroApi> {
    match c.filter(|c| !c.trim().is_empty()) {
        Some(c) if dados::util::parse_competencia(&c).is_none() => Err(ErroApi::requisicao("competência inválida; use AAAA-MM")),
        Some(c) => Ok(c),
        None => Ok(dados::metricas::competencia_padrao(pool, id).await?),
    }
}

#[derive(Deserialize)]
struct FiltroRecibo {
    competencia: Option<String>,
    grupo: String,
    limite: Option<i64>,
}

/// De onde vem um número da DRE: os lançamentos que o compõem, somados de novo.
async fn recibo(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroRecibo>) -> Resultado<dados::recibo::Recibo> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    let limite = f.limite.unwrap_or(200).clamp(1, 1000);
    dados::recibo::recibo(&e.pool, id, &competencia, &f.grupo, limite)
        .await?
        .map(Json)
        .ok_or_else(|| ErroApi::requisicao("grupo desconhecido"))
}

async fn origem_lancamento(State(e): State<AppEstado>, Path((id, lanc)): Path<(i64, i64)>) -> Resultado<dados::recibo::Origem> {
    exigir_cliente(&e.pool, id).await?;
    dados::recibo::origem(&e.pool, id, lanc)
        .await?
        .map(Json)
        .ok_or_else(|| ErroApi::nao_encontrado("lançamento não encontrado"))
}

/// Para o escritório, com a memória (anotações e resultado sem o que não se
/// repete); para o papel cliente, só as causas.
async fn por_que_mudou(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path(id): Path<i64>,
    Query(f): Query<FiltroCompetencia>,
) -> Resultado<Value> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    let invalida = || ErroApi::requisicao("competência inválida; use AAAA-MM");
    let v = if u.e_cliente() {
        serde_json::to_value(dados::causas::por_que_mudou(&e.pool, id, &competencia).await?.ok_or_else(invalida)?)
    } else {
        serde_json::to_value(dados::memoria::por_que_com_memoria(&e.pool, id, &competencia).await?.ok_or_else(invalida)?)
    };
    Ok(Json(v.unwrap_or_default()))
}

/// Comparação com empresas do mesmo CNAE (contas do motor; só mediana e quartis do grupo).
async fn benchmark(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<dados::benchmark::BenchmarkCliente> {
    exigir_cliente(&e.pool, id).await?;
    dados::benchmark::comparar(&e.pool, id).await?.map(Json).ok_or_else(|| ErroApi::nao_encontrado("cliente não encontrado"))
}

#[derive(Deserialize)]
struct CorpoCnae {
    cnae: String,
}

async fn definir_cnae(State(e): State<AppEstado>, Path(id): Path<i64>, Json(c): Json<CorpoCnae>) -> Resultado<dados::benchmark::BenchmarkCliente> {
    exigir_cliente(&e.pool, id).await?;
    dados::benchmark::definir_cnae(&e.pool, id, &c.cnae).await?.map_err(ErroApi::requisicao)?;
    benchmark(State(e), Path(id)).await
}

async fn caixa_13_semanas(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<dados::caixa::PrevisaoCaixa> {
    exigir_cliente(&e.pool, id).await?;
    dados::caixa::previsao(&e.pool, id)
        .await?
        .map(Json)
        .ok_or_else(|| ErroApi::nao_encontrado("sem extrato nem pagamentos lançados: não há base para prever o caixa"))
}

#[derive(Deserialize)]
struct FiltroDiario {
    competencia: Option<String>,
    periodo: Option<String>,
}

/// Resultado por dia, semana, quinzena ou mês, com a projeção do fim do mês (prévia até a aprovação).
async fn resultado_por_dia(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroDiario>) -> Resultado<dados::diario::Resultado> {
    use dados::diario::{Periodo, competencia_padrao, resultado};
    exigir_cliente(&e.pool, id).await?;
    let hoje = Local::now().date_naive();
    let periodo = match f.periodo.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => Periodo::ler(p).ok_or_else(|| ErroApi::requisicao("período inválido; use dia, semana, quinzena ou mes"))?,
        None => Periodo::Dia,
    };
    let competencia = match f.competencia.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()) {
        Some(c) if dados::util::parse_competencia(&c).is_none() => return Err(ErroApi::requisicao("competência inválida; use AAAA-MM")),
        Some(c) if c > dados::util::competencia_de(hoje) => return Err(ErroApi::requisicao("este mês ainda não começou")),
        Some(c) => c,
        None => competencia_padrao(&e.pool, id, hoje).await?,
    };
    resultado(&e.pool, id, &competencia, hoje, periodo)
        .await?
        .map(Json)
        .ok_or_else(|| ErroApi::nao_encontrado("sem lançamentos neste mês nem nos anteriores"))
}

async fn ponte(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroCompetencia>) -> Resultado<dados::recibo::Ponte> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    dados::recibo::ponte(&e.pool, id, &competencia)
        .await?
        .map(Json)
        .ok_or_else(|| ErroApi::nao_encontrado("sem dados para a ponte deste mês"))
}

// ---------- contabilidade (partidas dobradas geradas dos títulos) ----------

#[derive(Deserialize)]
struct FiltroContabil {
    de: Option<String>,
    ate: Option<String>,
    conta: Option<String>,
    inicio: Option<usize>,
    limite: Option<usize>,
}

/// Período pedido (padrão: o último mês fechado), já validado.
async fn periodo_contabil(pool: &SqlitePool, id: i64, f: &FiltroContabil) -> Result<(String, String), ErroApi> {
    exigir_cliente(pool, id).await?;
    let ate = competencia_ou_padrao(pool, id, f.ate.clone()).await?;
    let de = match f.de.clone().filter(|d| !d.trim().is_empty()) {
        Some(d) if dados::util::parse_competencia(&d).is_none() => return Err(ErroApi::requisicao("período inválido: use AAAA-MM")),
        Some(d) => d,
        None => ate.clone(),
    };
    if ate < de {
        return Err(ErroApi::requisicao("o fim do período vem antes do início"));
    }
    Ok((de, ate))
}

fn sem_lancamentos() -> ErroApi {
    ErroApi::nao_encontrado("cliente sem lançamentos")
}

async fn balancete(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroContabil>) -> Resultado<motor::contabil::Balancete> {
    let (de, ate) = periodo_contabil(&e.pool, id, &f).await?;
    let base = dados::contabil::resumo(&e.pool, id).await?.ok_or_else(sem_lancamentos)?;
    base.contabilidade.balancete(&de, &ate, &base.livro).map(Json).map_err(ErroApi::requisicao)
}

/// Razão: saldo e totais pelo resumo, linhas só dos títulos que mexem na conta.
async fn razao(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroContabil>) -> Resultado<motor::contabil::Razao> {
    let conta = f.conta.clone().filter(|c| !c.trim().is_empty()).ok_or_else(|| ErroApi::requisicao("informe a conta"))?;
    let (de, ate) = periodo_contabil(&e.pool, id, &f).await?;
    let limite = f.limite.unwrap_or(500).clamp(1, 5000);
    let r = dados::contabil::razao(&e.pool, id, conta.trim(), &de, &ate, limite).await?.ok_or_else(sem_lancamentos)?;
    r.map(Json).map_err(ErroApi::requisicao)
}

#[derive(Serialize)]
struct DiarioPagina {
    de: String,
    ate: String,
    total: usize,
    inicio: usize,
    lancamentos: Vec<motor::contabil::LancamentoDiario>,
}

async fn diario(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroContabil>) -> Resultado<DiarioPagina> {
    let (de, ate) = periodo_contabil(&e.pool, id, &f).await?;
    let base = dados::contabil::recorte(&e.pool, id, &de, &ate).await?.ok_or_else(sem_lancamentos)?;
    let inicio = f.inicio.unwrap_or(0);
    let (lancamentos, total) = base.contabilidade.diario_periodo(&de, &ate, inicio, f.limite.unwrap_or(200).clamp(1, 1000)).map_err(ErroApi::requisicao)?;
    Ok(Json(DiarioPagina { de, ate, total, inicio, lancamentos }))
}

impl From<dados::simples::ErroSimples> for ErroApi {
    fn from(e: dados::simples::ErroSimples) -> Self {
        match e {
            dados::simples::ErroSimples::Invalido(m) => ErroApi::requisicao(m),
            dados::simples::ErroSimples::Banco(b) => b.into(),
        }
    }
}

#[derive(Deserialize)]
struct FiltroSimples {
    competencia: Option<String>,
    folha: Option<f64>,
}

async fn simples(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroSimples>) -> Resultado<dados::simples::EstimativaDas> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    Ok(Json(dados::simples::estimar(&e.pool, id, &competencia, f.folha).await?))
}

/// DAS com as receitas separadas, a partir das notas (`null` = nenhuma nota com itens). Só o escritório.
async fn simples_separado(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroCompetencia>) -> Resultado<Option<dados::segregacao::Painel>> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    Ok(Json(dados::segregacao::painel(&e.pool, id, &competencia).await?))
}

/// Estimativa do Lucro Presumido no trimestre. O que já foi lançado de imposto, só para o escritório.
async fn presumido(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path(id): Path<i64>,
    Query(f): Query<FiltroCompetencia>,
) -> Resultado<dados::presumido::Painel> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    let mut p = dados::presumido::painel(&e.pool, id, &competencia).await?;
    if u.e_cliente() {
        p.lancado = None;
    }
    Ok(Json(p))
}

/// DAS-MEI do mês, limite do ano e DASN-SIMEI.
async fn mei(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroCompetencia>) -> Resultado<dados::mei::Painel> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    Ok(Json(dados::mei::painel(&e.pool, id, &competencia).await?))
}

/// Simples Nacional × Lucro Presumido nos últimos 12 meses fechados. Só o escritório.
async fn comparar_regimes(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroCompetencia>) -> Resultado<dados::comparar::Painel> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    Ok(Json(dados::comparar::painel(&e.pool, id, &competencia).await?))
}

#[derive(Deserialize)]
struct FiltroReforma {
    competencia: Option<String>,
    /// Parte das vendas a empresas, em % (0 a 100).
    b2b: Option<f64>,
    /// Alíquotas em % (ex.: 10.4 e 0.1).
    cbs: Option<f64>,
    ibs: Option<f64>,
}

async fn reforma(State(e): State<AppEstado>, Path(id): Path<i64>, Query(f): Query<FiltroReforma>) -> Resultado<dados::reforma::Simulacao> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, f.competencia).await?;
    let padrao = dados::reforma::Parametros::default();
    let fracao = |v: Option<f64>, max: f64, nome: &str| -> Result<Option<f64>, ErroApi> {
        match v {
            Some(x) if !(0.0..=max).contains(&x) => Err(ErroApi::requisicao(format!("{nome} deve ficar entre 0 e {max}"))),
            Some(x) => Ok(Some(x / 100.0)),
            None => Ok(None),
        }
    };
    let parametros = dados::reforma::Parametros {
        cbs: fracao(f.cbs, 40.0, "cbs")?.unwrap_or(padrao.cbs),
        ibs: fracao(f.ibs, 40.0, "ibs")?.unwrap_or(padrao.ibs),
        ..padrao
    };
    let b2b = fracao(f.b2b, 100.0, "b2b")?;
    Ok(Json(dados::reforma::simular_cliente(&e.pool, id, &competencia, b2b, parametros).await?))
}

#[derive(Deserialize)]
struct NovaTributacao {
    anexo_simples: Option<String>,
    #[serde(default)]
    fator_r: bool,
    /// Lucro Presumido: quando vem, só isto muda (o anexo e o fator R ficam como estão).
    atividades_presumido: Option<Vec<dados::presumido::Parte>>,
    /// Comparação de regimes: pode vir junto com as atividades; o anexo e o fator R do cadastro não mudam.
    comparacao_regimes: Option<dados::comparar::Informado>,
    /// MEI: quando vem (mesmo vazio, que apaga), só isto muda.
    atividade_mei: Option<String>,
}

async fn salvar_tributacao(State(e): State<AppEstado>, Path(id): Path<i64>, Json(t): Json<NovaTributacao>) -> Result<StatusCode, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    if let Some(a) = &t.atividade_mei {
        dados::mei::configurar(&e.pool, id, Some(a)).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    if let Some(i) = &t.comparacao_regimes {
        dados::comparar::configurar(&e.pool, id, i, t.atividades_presumido.as_deref()).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    if let Some(a) = &t.atividades_presumido {
        dados::presumido::configurar(&e.pool, id, a).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    dados::simples::configurar(&e.pool, id, t.anexo_simples.as_deref().filter(|a| !a.is_empty()), t.fator_r).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PedidoSimulacao {
    competencia: Option<String>,
    #[serde(default)]
    cenario: dados::simulacao::Cenario,
}

async fn simulacao(State(e): State<AppEstado>, Path(id): Path<i64>, Json(p): Json<PedidoSimulacao>) -> Resultado<dados::simulacao::Simulacao> {
    exigir_cliente(&e.pool, id).await?;
    let competencia = competencia_ou_padrao(&e.pool, id, p.competencia).await?;
    dados::simulacao::simular(&e.pool, id, &competencia, &p.cenario).await.map(Json).map_err(ErroApi::requisicao)
}

// ---------- pedidos de pendência ao cliente ----------

impl From<dados::pedidos::ErroPedido> for ErroApi {
    fn from(e: dados::pedidos::ErroPedido) -> Self {
        match e {
            dados::pedidos::ErroPedido::Invalido(m) => ErroApi { status: StatusCode::CONFLICT, mensagem: m },
            dados::pedidos::ErroPedido::NaoEncontrado => ErroApi::nao_encontrado("pedido não encontrado"),
            dados::pedidos::ErroPedido::Banco(b) => b.into(),
        }
    }
}

async fn listar_pedidos(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Resultado<Vec<dados::pedidos::PedidoDetalhe>> {
    exigir_cliente(&e.pool, id).await?;
    let lista = dados::pedidos::listar(&e.pool, id, u.e_cliente()).await?;
    // o link de resposta e o atalho do WhatsApp são do escritório
    Ok(Json(dados::pedidos::detalhar(&e.pool, &e.cofre, id, lista, !u.e_cliente(), &crate::contas::app_url()).await?))
}

/// Consulta leve para a tela se atualizar sozinha quando o cliente responde.
async fn versao_pedidos(State(e): State<AppEstado>, Path(id): Path<i64>) -> Result<Json<serde_json::Value>, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(json!({ "versao": dados::pedidos::versao(&e.pool, id).await? })))
}

async fn rascunho_pedido(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Path(id): Path<i64>) -> Resultado<dados::pedidos::Rascunho> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::pedidos::rascunho(&e.pool, id, &u.escritorio).await?))
}

#[derive(Deserialize)]
struct NovoPedido {
    assunto: String,
    corpo: String,
    #[serde(default)]
    itens: Vec<dados::pedidos::ItemPedido>,
}

async fn criar_pedido(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path(id): Path<i64>,
    Json(p): Json<NovoPedido>,
) -> Result<(StatusCode, Json<dados::pedidos::Pedido>), ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    let p = dados::pedidos::criar(&e.pool, id, Some(u.id), &p.assunto, &p.corpo, &p.itens).await?;
    Ok((StatusCode::CREATED, Json(p)))
}

async fn enviar_pedido(State(e): State<AppEstado>, Path((id, pedido)): Path<(i64, i64)>) -> Resultado<dados::pedidos::Pedido> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::pedidos::enviar(&e.pool, &e.cofre, id, pedido, &crate::whatsapp::envio()).await?))
}

#[derive(Deserialize)]
struct RespostaPedido {
    resposta: String,
}

async fn responder_pedido(State(e): State<AppEstado>, Path((id, pedido)): Path<(i64, i64)>, Json(r): Json<RespostaPedido>) -> Resultado<dados::pedidos::Pedido> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::pedidos::responder(&e.pool, id, pedido, &r.resposta).await?))
}

async fn resolver_pedido(State(e): State<AppEstado>, Path((id, pedido)): Path<(i64, i64)>) -> Resultado<dados::pedidos::Pedido> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::pedidos::encerrar(&e.pool, id, pedido, false).await?))
}

#[derive(Deserialize)]
struct DevolverItem {
    tipo: String,
    ref_ids: Vec<i64>,
    nota: String,
}

/// O cliente respondeu errado: o item volta para ele, com a nota, no mesmo link.
async fn devolver_pedido(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Path((id, pedido)): Path<(i64, i64)>,
    Json(d): Json<DevolverItem>,
) -> Resultado<dados::pedidos::Pedido> {
    if u.e_cliente() {
        return Err(ErroApi { status: StatusCode::FORBIDDEN, mensagem: "só o escritório devolve um item ao cliente".into() });
    }
    exigir_cliente(&e.pool, id).await?;
    if d.ref_ids.len() > 40 {
        return Err(ErroApi::requisicao("itens demais de uma vez"));
    }
    Ok(Json(dados::pedidos::devolver(&e.pool, id, pedido, &d.tipo, &d.ref_ids, &d.nota, &u.nome).await?))
}

async fn descartar_pedido(State(e): State<AppEstado>, Path((id, pedido)): Path<(i64, i64)>) -> Resultado<dados::pedidos::Pedido> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::pedidos::encerrar(&e.pool, id, pedido, true).await?))
}

#[derive(Deserialize)]
struct PedidoConciliacao {
    movimento_id: i64,
    lancamento_id: i64,
}

impl From<dados::higiene::ErroConciliacao> for ErroApi {
    fn from(e: dados::higiene::ErroConciliacao) -> Self {
        match e {
            dados::higiene::ErroConciliacao::Invalido(m) if m.contains("não encontrado") => ErroApi::nao_encontrado(m),
            dados::higiene::ErroConciliacao::Invalido(m) => ErroApi { status: StatusCode::CONFLICT, mensagem: m },
            dados::higiene::ErroConciliacao::Banco(b) => b.into(),
        }
    }
}

async fn conciliar_manual(State(e): State<AppEstado>, Path(id): Path<i64>, Json(p): Json<PedidoConciliacao>) -> Result<StatusCode, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    dados::higiene::conciliar_manual(&e.pool, id, p.movimento_id, p.lancamento_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn desfazer_conciliacao(State(e): State<AppEstado>, Path((id, movimento)): Path<(i64, i64)>) -> Result<StatusCode, ErroApi> {
    exigir_cliente(&e.pool, id).await?;
    if dados::higiene::desfazer_conciliacao(&e.pool, id, movimento).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ErroApi::nao_encontrado("movimento não encontrado ou não conciliado"))
    }
}

async fn listar_avisos(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<Vec<dados::avisos::Aviso>> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::avisos::listar(&e.pool, id).await?))
}

/// Há enviador ligado? (e-mail, WhatsApp pela API). Sem ele, nada sai: fica na fila.
pub fn envio_ligado() -> (bool, bool) {
    (dados::emails::EnviadorConfigurado::do_ambiente().is_some(), dados::whatsapp::EnviadorWhatsapp::do_ambiente().is_some())
}

/// GET /api/envios: se há enviador ligado e (para o sócio) o que está na fila sem ter saído.
async fn envios(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Resultado<Value> {
    let (email, whatsapp) = envio_ligado();
    let fila = if u.e_socio() {
        let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
        dados::emails::fila(&e.pool, u.escritorio_id, &ids, 100).await?
    } else {
        Vec::new()
    };
    Ok(Json(json!({"email_ligado": email, "whatsapp_ligado": whatsapp, "fila": fila})))
}

#[derive(Deserialize)]
struct FiltroOperacao {
    /// `conferir=1` refaz a soma dos lançamentos e compara com o agregado (lê a base toda).
    #[serde(default)]
    conferir: Option<String>,
}

/// Métricas de operação do escritório: volumes, ingestões das últimas 24 h,
/// fontes com problema, avisos na fila, sessões e (opcional) conferência do agregado.
async fn operacao(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Query(f): Query<FiltroOperacao>,
) -> Resultado<Value> {
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    let lista = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into());
    let conta = |sql: &'static str| {
        let pool = e.pool.clone();
        let lista = lista.clone();
        async move { sqlx::query_scalar::<_, i64>(sql).bind(lista).fetch_one(&pool).await }
    };
    let lancamentos = conta("SELECT COUNT(*) FROM lancamentos WHERE cliente_id IN (SELECT value FROM json_each(?))").await?;
    let fontes = conta("SELECT COUNT(*) FROM fontes WHERE tipo <> 'ajuste' AND cliente_id IN (SELECT value FROM json_each(?))").await?;
    let fontes_erro = conta("SELECT COUNT(*) FROM fontes WHERE status = 'erro' AND cliente_id IN (SELECT value FROM json_each(?))").await?;
    let agendadas = conta("SELECT COUNT(*) FROM fontes WHERE agendamento <> 'manual' AND cliente_id IN (SELECT value FROM json_each(?))").await?;
    let ing_ok = conta(
        "SELECT COUNT(*) FROM ingestoes WHERE status = 'sucesso' AND iniciada_em >= datetime('now', '-1 day')
         AND cliente_id IN (SELECT value FROM json_each(?))",
    )
    .await?;
    let ing_erro = conta(
        "SELECT COUNT(*) FROM ingestoes WHERE status = 'erro' AND iniciada_em >= datetime('now', '-1 day')
         AND cliente_id IN (SELECT value FROM json_each(?))",
    )
    .await?;
    let avisos = conta("SELECT COUNT(*) FROM avisos WHERE status = 'pendente' AND cliente_id IN (SELECT value FROM json_each(?))").await?;
    let revisados = conta("SELECT COUNT(*) FROM fechamentos WHERE status = 'revisado' AND cliente_id IN (SELECT value FROM json_each(?))").await?;
    let rascunhos = conta("SELECT COUNT(*) FROM fechamentos WHERE status = 'rascunho' AND cliente_id IN (SELECT value FROM json_each(?))").await?;
    let sessoes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sessoes s JOIN usuarios us ON us.id = s.usuario_id
         WHERE us.escritorio_id = ? AND s.expira_em > datetime('now')",
    )
    .bind(u.escritorio_id)
    .fetch_one(&e.pool)
    .await?;
    let conferencia = if f.conferir.as_deref() == Some("1") {
        let inicio = std::time::Instant::now();
        let mut divergentes = 0;
        for id in &ids {
            divergentes += dados::agregado::divergencias(&e.pool, Some(*id)).await?.len();
            divergentes += dados::contabil::divergencias(&e.pool, *id).await? as usize;
        }
        json!({"divergencias": divergentes, "ms": inicio.elapsed().as_millis() as u64})
    } else {
        Value::Null
    };
    // valor entregue: aprovados sem edição, correções do verificador, horas poupadas (estimativa) e custo da IA
    let sem_edicao = conta(
        "SELECT COUNT(*) FROM fechamentos f WHERE f.status = 'revisado' AND f.cliente_id IN (SELECT value FROM json_each(?))
         AND NOT EXISTS (SELECT 1 FROM fechamento_edicoes e WHERE e.fechamento_id = f.id)",
    )
    .await?;
    let minutos_por_fechamento: f64 = std::env::var("MINUTOS_POUPADOS_POR_FECHAMENTO").ok().and_then(|v| v.parse().ok()).unwrap_or(120.0);
    let uso: Vec<(String, String, i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT origem, modelo, COUNT(*), SUM(tokens_entrada), SUM(tokens_saida), SUM(tokens_cache_lido), SUM(tokens_cache_gravado)
         FROM uso_ia WHERE escritorio_id = ? AND criado_em >= datetime('now', '-30 days') GROUP BY origem, modelo",
    )
    .bind(u.escritorio_id)
    .fetch_all(&e.pool)
    .await?;
    let mut custo = Some(0.0_f64);
    let (mut chamadas, mut correcoes, mut fech_ia) = (0, 0, 0);
    let (mut t_in, mut t_out) = (0, 0);
    for (origem, modelo, n, ent, sai, lido, gravado) in &uso {
        chamadas += n;
        t_in += ent + lido + gravado;
        t_out += sai;
        match origem.as_str() {
            "fechamento_correcao" => correcoes += n,
            "fechamento" => fech_ia += n,
            _ => {}
        }
        custo = match (custo, ia::preco_por_mtok(modelo)) {
            (Some(c), Some((pe, ps, pl, pg))) => Some(c + (*ent as f64 * pe + *sai as f64 * ps + *lido as f64 * pl + *gravado as f64 * pg) / 1e6),
            _ => None,
        };
    }
    let emails: Vec<(String, i64)> = sqlx::query_as("SELECT status, COUNT(*) FROM emails_sistema WHERE escritorio_id = ? GROUP BY status")
        .bind(u.escritorio_id)
        .fetch_all(&e.pool)
        .await?;
    let valor = json!({
        "fechamentos_revisados": revisados,
        "aprovados_sem_edicao": sem_edicao,
        "pct_aprovados_sem_edicao": (revisados > 0).then(|| sem_edicao as f64 / revisados as f64),
        "horas_poupadas_estimadas": (revisados as f64 * minutos_por_fechamento / 60.0 * 10.0).round() / 10.0,
        "premissa_horas": format!("{minutos_por_fechamento} min poupados por fechamento revisado (ajuste em MINUTOS_POUPADOS_POR_FECHAMENTO)"),
        "ia_30d": {
            "chamadas": chamadas,
            "fechamentos_com_ia": fech_ia,
            "correcoes_do_verificador": correcoes,
            "tokens_entrada": t_in,
            "tokens_saida": t_out,
            "custo_estimado_usd": custo.map(|c| (c * 100.0).round() / 100.0),
        },
    });
    Ok(Json(json!({
        "valor": valor,
        "emails_sistema": emails.into_iter().collect::<std::collections::BTreeMap<_, _>>(),
        "versao": env!("CARGO_PKG_VERSION"),
        "no_ar_ha_s": INICIO.get().map(|i| i.elapsed().as_secs()).unwrap_or(0),
        "ia_configurada": e.ia.is_some(),
        "clientes": ids.len(),
        "lancamentos": lancamentos,
        "fontes": {"total": fontes, "com_erro": fontes_erro, "agendadas": agendadas},
        "ingestoes_24h": {"sucesso": ing_ok, "erro": ing_erro},
        "fechamentos": {"revisados": revisados, "rascunhos": rascunhos},
        "avisos_pendentes": avisos,
        "sessoes_ativas": sessoes,
        "agregado": conferencia,
        "backup": backup_externo(&e.armazem),
        "retencao_bruto": {"anos": dados::retencao::anos_do_ambiente(), "ultima": dados::retencao::ultima(&e.pool).await?},
    })))
}

/// Uma conferência em segundo plano por vez (ver `saude_dados`).
static CONFERINDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Saúde dos dados da carteira: problemas por cliente com o R$ em jogo, e o backup.
async fn saude_dados(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Resultado<Value> {
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    let p = dados::saude_dados::painel(&e.pool, &ids, dados::agenda::agora()).await?;
    // base anterior à conferência (ou cliente sem leitura desde então): confere em segundo
    // plano, um por vez, sem segurar a resposta; a próxima abertura já mostra o resultado
    let pendentes: Vec<i64> = p.clientes.iter().filter(|c| c.conferido_em.is_none()).map(|c| c.cliente_id).collect();
    let conferindo = !pendentes.is_empty() && !CONFERINDO.swap(true, std::sync::atomic::Ordering::SeqCst);
    if conferindo {
        let pool = e.pool.clone();
        tokio::spawn(async move {
            for id in pendentes {
                if let Err(err) = dados::conferencia::rodar(&pool, id).await {
                    tracing::warn!(cliente_id = id, erro = %err, "conferência em segundo plano falhou");
                }
            }
            CONFERINDO.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }
    Ok(Json(json!({"clientes": p.clientes, "resumo": p.resumo, "backup": backup_externo(&e.armazem), "conferindo": conferindo || CONFERINDO.load(std::sync::atomic::Ordering::SeqCst)})))
}

/// Réplica fora do servidor (Litestream, ligada por scripts/iniciar.sh). Mostra só o tipo e o
/// bucket: o resto da URL (endpoint, região) e as credenciais ficam no servidor.
fn backup_externo(armazem: &dados::armazem::Armazem) -> Value {
    let mut v = descrever_replica(std::env::var("LITESTREAM_REPLICA_URL").ok());
    v["arquivos"] = json!({"destino": armazem.destino, "fora_do_servidor": armazem.fora_do_servidor});
    v
}

fn descrever_replica(url: Option<String>) -> Value {
    match url.filter(|u| !u.trim().is_empty()) {
        Some(url) => {
            let (tipo, resto) = url.split_once("://").unwrap_or(("?", ""));
            let bucket = resto.split(['/', '?']).next().unwrap_or("");
            json!({"replica_externa": true, "destino": format!("{tipo}://{bucket}")})
        }
        None => json!({"replica_externa": false, "destino": null}),
    }
}

/// Carteira do escritório: clientes visíveis ordenados por prioridade de atenção.
async fn carteira(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Resultado<Vec<dados::carteira::LinhaCarteira>> {
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    Ok(Json(dados::carteira::carteira(&e.pool, &ids, dados::agenda::agora()).await?))
}

/// "Quem é afetado": por regra de 2027, os clientes visíveis e a diferença em R$ que o motor calcula.
async fn afetados(State(e): State<AppEstado>, Extension(u): Extension<Usuario>, Query(f): Query<FiltroCompetencia>) -> Resultado<dados::afetados::Painel> {
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    let competencia = f.competencia.unwrap_or_else(|| dados::simples::JANELA_NOVA_DESDE.to_string());
    Ok(Json(dados::afetados::painel(&e.pool, &ids, &competencia).await?))
}

/// O maior aviso do mês em curso de cada cliente visível. À parte da carteira, que não espera por ele.
async fn avisos_da_carteira(State(e): State<AppEstado>, Extension(u): Extension<Usuario>) -> Resultado<Vec<dados::avisos_mes::ResumoAvisos>> {
    let ids = acesso::clientes_visiveis(&e.pool, &u).await?;
    Ok(Json(dados::avisos_mes::carteira(&e.pool, &ids, Local::now().date_naive()).await?))
}

async fn avisos_do_mes(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<dados::avisos_mes::AvisosDoMes> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(dados::avisos_mes::do_cliente(&e.pool, id, Local::now().date_naive()).await?))
}

async fn reabrir_fechamento(
    State(e): State<AppEstado>,
    Path((id, competencia)): Path<(i64, String)>,
) -> Result<Json<ia::fechamento::Fechamento>, ia::fechamento::Recusa> {
    exigir_cliente(&e.pool, id).await?;
    Ok(Json(ia::fechamento::definir_revisao(&e.pool, id, &competencia, None).await?))
}

impl From<dados::plano_contas::ErroPlano> for ErroApi {
    fn from(e: dados::plano_contas::ErroPlano) -> Self {
        match e {
            dados::plano_contas::ErroPlano::Invalido(m) => ErroApi::requisicao(m),
            dados::plano_contas::ErroPlano::NaoEncontrada => ErroApi::nao_encontrado("categoria não encontrada"),
            dados::plano_contas::ErroPlano::Banco(b) => b.into(),
        }
    }
}

#[derive(Serialize)]
struct PlanoContas {
    grupos: Vec<serde_json::Value>,
    contas: Vec<dados::plano_contas::ContaGerencial>,
}

async fn plano_contas(State(e): State<AppEstado>, Path(id): Path<i64>) -> Resultado<PlanoContas> {
    exigir_cliente(&e.pool, id).await?;
    let grupos = dados::plano_contas::grupos_validos().into_iter().map(|(g, r)| json!({"grupo": g, "rotulo": r})).collect();
    Ok(Json(PlanoContas { grupos, contas: dados::plano_contas::listar(&e.pool, id).await? }))
}

#[derive(Deserialize)]
struct PedidoReclassificar {
    /// null = voltar para a classificação automática.
    grupo: Option<String>,
}

async fn reclassificar(
    State(e): State<AppEstado>,
    Path((id, categoria)): Path<(i64, i64)>,
    Json(p): Json<PedidoReclassificar>,
) -> Resultado<dados::plano_contas::ContaGerencial> {
    exigir_cliente(&e.pool, id).await?;
    let conta = dados::plano_contas::reclassificar(&e.pool, id, categoria, p.grupo.as_deref()).await?;
    // a correção do contador vale para os próximos envios de planilha do escritório
    let escritorio: Option<i64> = sqlx::query_scalar("SELECT escritorio_id FROM clientes WHERE id = ?").bind(id).fetch_one(&e.pool).await?;
    if let Some(esc) = escritorio {
        dados::memoria_leitura::corrigir_grupo(&e.pool, esc, &conta.nome, &conta.tipo, p.grupo.as_deref()).await?;
    }
    Ok(Json(conta))
}

/// Orçamento por planilha (.csv, .xlsx ou .xls no campo `arquivo`).
async fn importar_orcamento(
    State(e): State<AppEstado>,
    Path(id): Path<i64>,
    mut multipart: Multipart,
) -> Resultado<dados::fpa::ResultadoImportacao> {
    exigir_cliente(&e.pool, id).await?;
    let mut arquivo: Option<(String, Vec<u8>)> = None;
    while let Some(campo) = multipart.next_field().await.map_err(|err| ErroApi::requisicao(format!("multipart inválido: {err}")))? {
        if campo.name() == Some("arquivo") {
            let nome = campo.file_name().unwrap_or("orcamento.csv").to_lowercase();
            let bytes = campo.bytes().await.map_err(|err| ErroApi::requisicao(format!("falha ao ler o arquivo: {err}")))?;
            arquivo = Some((nome, bytes.to_vec()));
        }
    }
    let (nome, bytes) = arquivo.ok_or_else(|| ErroApi::requisicao("envie a planilha no campo 'arquivo'"))?;
    let linhas = if nome.ends_with(".xlsx") || nome.ends_with(".xls") {
        fontes::planilha::ler_xlsx(&bytes)
    } else {
        fontes::planilha::ler_csv(&bytes)
    }
    .map_err(|err| ErroApi::requisicao(err.to_string()))?;
    let orcamento = dados::fpa::ler_orcamento(&linhas).map_err(ErroApi::requisicao)?;
    Ok(Json(dados::fpa::importar_orcamento(&e.pool, id, &orcamento).await.map_err(ErroApi::requisicao)?))
}

#[derive(Deserialize)]
struct PedidoChat {
    cliente_id: Option<i64>,
    #[serde(default)]
    mensagens: Vec<agente::MensagemChat>,
}

async fn chat(
    State(e): State<AppEstado>,
    Extension(u): Extension<Usuario>,
    Json(p): Json<PedidoChat>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (tx, rx) = mpsc::channel::<agente::Evento>(32);
    let estado = e.clone();
    tokio::spawn(async move {
        let permitidos = acesso::clientes_visiveis(&estado.pool, &u).await.unwrap_or_default();
        // usuário cliente conversa sempre sobre a própria empresa
        let cliente = if u.e_cliente() { u.cliente_id } else { p.cliente_id };
        if let Some(id) = cliente
            && !permitidos.contains(&id) {
                let _ = tx.send(agente::evento("erro", json!({"mensagem": format!("cliente {id} não encontrado")}))).await;
                let _ = tx.send(agente::evento("fim", json!({}))).await;
                return;
            }
        let proponente = (!u.e_cliente()).then(|| ia::Proponente { escritorio_id: u.escritorio_id, nome: u.nome.clone(), referencia: None });
        let escopo = ia::Escopo { cliente, permitidos, proponente };
        agente::conversar(estado.ia.clone(), estado.pool.clone(), estado.pool_leitura.clone(), escopo, p.mensagens, tx).await;
    });
    let stream = futures::stream::unfold(rx, |mut rx| async move {
        let ev = rx.recv().await?;
        let evento = Event::default().event(ev.nome).data(ev.dados.to_string());
        Some((Ok(evento), rx))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

fn resposta_ao_panico(erro: Box<dyn std::any::Any + Send + 'static>) -> axum::response::Response {
    let detalhe = erro
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| erro.downcast_ref::<&str>().copied())
        .unwrap_or("sem detalhe");
    tracing::error!(detalhe, "pânico ao atender a requisição");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "erro": "erro interno; a equipe foi avisada no registro do servidor" })),
    )
        .into_response()
}

#[cfg(test)]
mod testes_backup {
    use super::descrever_replica;

    #[test]
    fn replica_mostra_so_tipo_e_bucket() {
        let v = descrever_replica(Some("s3://ledvia-backup/ledvia.db?endpoint=https://conta.r2.cloudflarestorage.com&region=auto".into()));
        assert_eq!(v["replica_externa"], true);
        assert_eq!(v["destino"], "s3://ledvia-backup");
        assert_eq!(descrever_replica(Some("  ".into()))["replica_externa"], false);
        assert_eq!(descrever_replica(None)["destino"], serde_json::Value::Null);
    }
}
