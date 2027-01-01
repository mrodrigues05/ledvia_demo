//! Ledvia — camada de dados.
//!
//! Ingestão genérica em três camadas (bruto → padronizado → analítico):
//! qualquer fonte (ERP via API, planilha, extrato OFX, XML de NF-e...) é um
//! plugin com dois papéis: EXTRATOR (busca/lê e devolve registros brutos) e
//! NORMALIZADOR (converte um registro bruto no modelo contábil padronizado,
//! sem credenciais, o que permite reprocessar a partir da camada bruta).

pub mod cadastro;
pub mod carteira;
pub mod checklist;
pub mod caixa;
pub mod causas;
pub use motor::classificar;
pub mod cofre;
pub mod comparar;
pub mod kit_contador;
pub mod conferencia;
pub mod contrato;
pub mod demo;
pub mod desfazer;
pub mod diario;
pub mod dominio;
pub mod duplicidades;
pub mod emails;
pub mod email_entrada;
pub mod folha;
pub mod exclusoes;
pub mod agenda;
pub mod ajustes;
pub mod agregado;
pub mod aprovacao;
pub mod armazem;
pub mod avisos;
pub mod avisos_mes;
pub mod benchmark;
pub use motor::calculadora;
pub mod formulas;
pub mod higiene;
pub mod importar_carteira;
mod indices;
pub mod lgpd;
pub mod contabil;
pub mod livro;
pub mod marca;
pub mod memoria;
pub mod memoria_leitura;
pub mod fpa;
pub mod fontes;
pub mod metricas;
pub mod notas;
pub mod obrigacoes;
pub mod notas_gov;
pub mod oportunidades;
pub mod reforma;
pub mod retencao;
pub mod revisao;
pub mod saude_dados;
pub mod papeis;
pub mod pgdas;
pub mod honorarios;
pub mod pedidos;
pub mod plano_contas;
pub mod afetados;
pub mod mei;
pub mod presumido;
pub mod recibo;
pub mod relatorio;
pub mod segregacao;
pub mod simples;
pub mod simulacao;
pub mod modelo;
pub mod pipeline;
pub mod util;
pub mod trava_leitura;
pub mod whatsapp;

use std::str::FromStr;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

/// Migrações do esquema (camadas + tabelas da aplicação).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Quanto do arquivo o SQLite lê direto da memória do sistema (256 MB). O cache padrão é de 2 MB
/// por conexão: em leituras grandes, metade do tempo ia em reler páginas do disco.
const MMAP: &str = "268435456";

/// Abre o banco (criando o arquivo se preciso), liga chaves estrangeiras e
/// aplica as migrações.
pub async fn conectar(url: &str) -> anyhow::Result<SqlitePool> {
    let opcoes = SqliteConnectOptions::from_str(url)?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .pragma("mmap_size", MMAP)
        .busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(opcoes)
        .await?;
    MIGRATOR.run(&pool).await?;
    plano_contas::atualizar_automaticas(&pool).await?;
    Ok(pool)
}

/// Pool somente-leitura sobre o mesmo arquivo, usado pelas consultas geradas
/// pela IA (defesa em profundidade, além do validador de SQL). Só lê as tabelas
/// de `trava_leitura`: qualquer outra é negada pelo próprio banco.
pub async fn conectar_leitura(url: &str) -> anyhow::Result<SqlitePool> {
    let opcoes = SqliteConnectOptions::from_str(url)?
        .read_only(true)
        .busy_timeout(Duration::from_secs(5))
        .pragma("mmap_size", MMAP)
        .pragma("query_only", "ON");
    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .after_connect(|conn, _| Box::pin(trava_leitura::ligar(conn)))
        .connect_with(opcoes)
        .await?;
    Ok(pool)
}
