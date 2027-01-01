//! Ledvia — back-end (axum). Biblioteca para permitir testes HTTP.

pub mod acesso;
pub mod acoes;
pub mod observabilidade;
pub mod recuperacao;
pub mod avaliacao_leitura;
pub mod api;
pub mod carteira_importar;
pub mod contas;
pub mod diagnostico;
pub mod dominio;
pub mod email_entrada;
pub mod folha;
pub mod ia;
pub mod importar;
pub mod marca;
pub mod mcp;
pub mod memoria;
pub mod notas_gov;
pub mod oportunidades;
pub mod piloto;
pub mod preparo;
pub mod relatorio;
pub mod rotinas;
pub mod tokens_api;
pub mod totp;
pub mod obrigacoes;
pub mod pgdas;
pub mod honorarios;
pub mod whatsapp;

use std::path::Path;
use std::sync::Arc;

pub use api::{AppEstado, Estado, rotas};

/// Monta o estado da aplicação a partir do ambiente.
pub async fn estado_do_ambiente(url_banco: &str) -> anyhow::Result<AppEstado> {
    let pool = dados::conectar(url_banco).await?;
    let pool_leitura = dados::conectar_leitura(url_banco).await?;
    let cofre = dados::cofre::Cofre::do_ambiente(Path::new(".chave_credenciais"))?;
    let armazem = dados::armazem::Armazem::do_ambiente(url_banco)?;
    tracing::info!("arquivos originais em: {}", armazem.destino);
    Ok(Arc::new(Estado { pool, pool_leitura, cofre, ia: ia::Ia::do_ambiente(), armazem }))
}

/// Arquivos que ainda estão dentro do banco (versões antigas) vão para o armazenamento, e o
/// que sobrou no armazenamento sem uso sai. Em segundo plano, ao iniciar.
pub fn iniciar_arrumacao_de_arquivos(estado: AppEstado) {
    tokio::spawn(async move {
        match dados::memoria_leitura::mover_para_armazem(&estado.pool, &estado.armazem).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("{n} arquivo(s) original(is) saíram do banco para {}", estado.armazem.destino),
            Err(e) => tracing::warn!("arquivos ainda no banco não foram movidos: {e}"),
        }
        match dados::memoria_leitura::limpar_orfaos(&estado.pool, &estado.armazem).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("{n} arquivo(s) sem uso apagado(s) do armazenamento"),
            Err(e) => tracing::warn!("limpeza de arquivos sem uso: {e}"),
        }
    });
}

/// Fila das importações: retoma as que ficaram no meio (servidor caiu ou
/// reiniciou) ao iniciar e a cada 30 s. Segura com vários servidores.
pub fn iniciar_fila_de_importacoes(estado: AppEstado) {
    importar::segundo_plano::iniciar(estado);
}

/// Calcula em segundo plano a chave das descrições que ainda não a têm (base que veio
/// de antes da migração 0049): a primeira tela de sugestões não espera por isso.
pub fn iniciar_chaves_de_descricao(estado: AppEstado) {
    tokio::spawn(async move {
        let clientes: Vec<i64> = match sqlx::query_scalar("SELECT DISTINCT cliente_id FROM lancamentos WHERE chave_descricao IS NULL").fetch_all(&estado.pool).await {
            Ok(c) => c,
            Err(e) => return tracing::warn!(erro = %e, "chaves de descrição: não consegui listar os clientes"),
        };
        for c in clientes {
            match dados::higiene::preencher_chaves(&estado.pool, c).await {
                Ok(n) if n > 0 => tracing::info!(cliente = c, n, "chaves de descrição calculadas"),
                Ok(_) => {}
                Err(e) => tracing::warn!(cliente = c, erro = %e, "chaves de descrição não calculadas"),
            }
        }
    });
}

/// Agendador das sincronizações: a cada minuto, executa as fontes cuja hora
/// chegou. Desligue com `AGENDADOR=desligado` (por exemplo, com várias
/// instâncias e um processo de agendamento separado).
pub fn iniciar_agendador(estado: AppEstado) {
    if std::env::var("AGENDADOR").is_ok_and(|v| v == "desligado") {
        tracing::info!("agendador desligado (AGENDADOR=desligado)");
        return;
    }
    tokio::spawn(async move {
        let mut relogio = tokio::time::interval(std::time::Duration::from_secs(60));
        relogio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut voltas: u64 = 0;
        loop {
            relogio.tick().await;
            // fontes paradas (sem dados novos): aviso aos sócios, de hora em hora, um por episódio
            if voltas.is_multiple_of(60) {
                match dados::saude_dados::alertar_desatualizadas(&estado.pool, dados::agenda::agora()).await {
                    Ok(0) => {}
                    Ok(n) => tracing::info!(n, "alertas de fonte parada"),
                    Err(e) => tracing::error!("alerta de fonte parada: {e}"),
                }
            }
            // retenção da camada bruta: versões substituídas há mais do prazo, uma vez por dia
            if voltas.is_multiple_of(24 * 60) {
                match dados::retencao::aplicar(&estado.pool, dados::retencao::anos_do_ambiente(), dados::agenda::agora()).await {
                    Ok(e) if e.removidos > 0 => tracing::info!(removidos = e.removidos, corte = %e.corte, ms = e.ms, "retenção da camada bruta"),
                    Ok(_) => {}
                    Err(e) => tracing::error!("retenção da camada bruta: {e}"),
                }
            }
            voltas += 1;
            match dados::agenda::executar_pendentes(&estado.pool, &estado.cofre, dados::agenda::agora()).await {
                Ok(feitas) if !feitas.is_empty() => tracing::info!(n = feitas.len(), "sincronizações agendadas executadas"),
                Ok(_) => {}
                Err(e) => tracing::error!("agendador: {e}"),
            }
            // notas direto do governo: a busca diária com o certificado de cada cliente
            match notas_gov::executar_pendentes(&estado).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(n, "buscas de notas no governo executadas"),
                Err(e) => tracing::error!("notas do governo: {e}"),
            }
            // preparo automático: no dia configurado, confere a carteira e deixa propostas
            match preparo::automaticos_devidos(&estado.pool, chrono::Local::now().date_naive()).await {
                Ok(devidos) => {
                    for (escritorio, competencia) in devidos {
                        match preparo::automatico(&estado.pool, escritorio, &competencia).await {
                            Ok(p) => tracing::info!(escritorio, competencia, clientes = p.clientes.len(), "mês preparado"),
                            Err(e) => tracing::error!("preparo automático: {}", e.mensagem),
                        }
                    }
                }
                Err(e) => tracing::error!("preparo automático: {e}"),
            }
            // rotinas do escritório: as ativas devidas hoje
            match rotinas::executar_devidas(&estado, chrono::Local::now().date_naive()).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(n, "rotinas executadas"),
                Err(e) => tracing::error!("rotinas: {e}"),
            }
            // fechamento automático: no dia configurado, rascunhos do mês anterior
            match ia::fila::lotes_automaticos_devidos(&estado.pool, chrono::Local::now().date_naive()).await {
                Ok(devidos) => {
                    for (escritorio, competencia) in devidos {
                        match ia::fila::criar_lote(&estado.pool, escritorio, &competencia, "automatico", None).await {
                            Ok(Some(lote)) => {
                                tracing::info!(escritorio, competencia, "gerando fechamentos automáticos");
                                if let Err(e) = ia::fila::executar_lote(estado.clone(), escritorio, lote, competencia).await {
                                    tracing::error!("lote automático {lote}: {e}");
                                }
                            }
                            Ok(None) => {}
                            Err(e) => tracing::error!("lote automático: {}", e.mensagem),
                        }
                    }
                }
                Err(e) => tracing::error!("fechamento automático: {e}"),
            }
        }
    });
}

/// Caixa de saída: a cada minuto envia e-mails pendentes (avisos ao cliente e
/// e-mails de conta e operação) com o enviador configurado (`RESEND_API_KEY`,
/// `EMAIL_WEBHOOK_URL` ou `EMAIL_DIR`) e limpa sessões e tokens vencidos. Sem enviador, os e-mails
/// ficam pendentes e aparecem na tela de operação.
pub fn iniciar_caixa_de_saida(estado: AppEstado) {
    let enviador = dados::emails::EnviadorConfigurado::do_ambiente();
    match &enviador {
        Some(e) => tracing::info!(enviador = e.descricao(), "envio de e-mails ligado"),
        None => tracing::warn!("sem enviador de e-mail (RESEND_API_KEY, EMAIL_WEBHOOK_URL ou EMAIL_DIR): e-mails ficam pendentes"),
    }
    let whatsapp = dados::whatsapp::EnviadorWhatsapp::do_ambiente();
    if whatsapp.is_some() {
        tracing::info!("envio pelo WhatsApp ligado");
    }
    tokio::spawn(async move {
        let mut relogio = tokio::time::interval(std::time::Duration::from_secs(60));
        relogio.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            relogio.tick().await;
            if let Some(w) = &whatsapp {
                whatsapp_da_rodada(&estado, w).await;
            }
            if let Err(e) = contas::limpar_vencidos(&estado.pool).await {
                tracing::error!("limpeza de sessões: {e}");
            }
            let Some(env) = &enviador else { continue };
            match dados::emails::despachar(&estado.pool, env, 50).await {
                Ok((0, 0)) => {}
                Ok((ok, falhas)) => tracing::info!(ok, falhas, "e-mails do sistema"),
                Err(e) => tracing::error!("e-mails do sistema: {e}"),
            }
            match dados::avisos::despachar(&estado.pool, env, 50).await {
                Ok((0, 0)) => {}
                Ok((ok, falhas)) => tracing::info!(ok, falhas, "avisos aos clientes"),
                Err(e) => tracing::error!("avisos: {e}"),
            }
        }
    });
}

/// WhatsApp na rodada da caixa de saída: lembretes devidos (pedido sem resposta
/// há 3 dias, no máximo 2) e envio das mensagens pendentes.
async fn whatsapp_da_rodada(estado: &AppEstado, w: &dados::whatsapp::EnviadorWhatsapp) {
    let envio = whatsapp::envio();
    match dados::pedidos::lembretes_devidos(&estado.pool).await {
        Ok(devidos) => {
            for (cliente, pedido) in devidos {
                if let Err(e) = dados::pedidos::lembrar(&estado.pool, &estado.cofre, cliente, pedido, &envio).await {
                    tracing::warn!("lembrete do pedido {pedido}: {e}");
                }
            }
        }
        Err(e) => tracing::error!("lembretes: {e}"),
    }
    match dados::avisos::despachar(&estado.pool, w, 50).await {
        Ok((0, 0)) => {}
        Ok((ok, falhas)) => tracing::info!(ok, falhas, "mensagens de WhatsApp"),
        Err(e) => tracing::error!("whatsapp: {e}"),
    }
}
