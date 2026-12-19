//! Utilitários HTTP compartilhados pelos plugins de API (cliente, OAuth2).

use std::time::Duration;

use serde_json::Value;

use super::ErroFonte;

pub fn cliente_http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent("contabil-ia/0.1")
        .build()
        .expect("cliente HTTP")
}

pub(crate) fn cfg_texto(config: &Value, campo: &str) -> Option<String> {
    config.get(campo).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

pub(crate) fn cfg_obrigatorio(config: &Value, campo: &str) -> Result<String, ErroFonte> {
    cfg_texto(config, campo).ok_or_else(|| ErroFonte::Config(format!("campo '{campo}' é obrigatório")))
}

/// Credenciais OAuth2 com refresh token (Conta Azul, Bling).
#[derive(Debug, Clone)]
pub struct OAuth {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    pub access_token: Option<String>,
    pub token_url: String,
    /// Houve renovação nesta extração (a config precisa ser regravada).
    pub renovado: bool,
}

impl OAuth {
    pub fn da_config(config: &Value, token_url_padrao: &str) -> Result<Self, ErroFonte> {
        Ok(OAuth {
            client_id: cfg_obrigatorio(config, "client_id")?,
            client_secret: cfg_obrigatorio(config, "client_secret")?,
            refresh_token: cfg_obrigatorio(config, "refresh_token")?,
            access_token: cfg_texto(config, "access_token"),
            token_url: cfg_texto(config, "token_url").unwrap_or_else(|| token_url_padrao.to_string()),
            renovado: false,
        })
    }

    /// Troca o refresh token por um novo access token (Basic client_id:client_secret).
    pub async fn renovar(&mut self, http: &reqwest::Client) -> Result<(), ErroFonte> {
        let resp = http
            .post(&self.token_url)
            .basic_auth(&self.client_id, Some(&self.client_secret))
            .form(&[("grant_type", "refresh_token"), ("refresh_token", self.refresh_token.as_str())])
            .send()
            .await?;
        let status = resp.status();
        let corpo: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(ErroFonte::Autenticacao(format!(
                "falha ao renovar o token OAuth (HTTP {status}): {corpo}"
            )));
        }
        let token = corpo
            .get("access_token")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ErroFonte::Autenticacao("resposta de token sem access_token".into()))?;
        self.access_token = Some(token.to_string());
        if let Some(novo) = corpo.get("refresh_token").and_then(|v| v.as_str()) {
            self.refresh_token = novo.to_string();
        }
        self.renovado = true;
        Ok(())
    }

    /// Config original com os tokens atualizados.
    pub fn config_atualizada(&self, original: &Value) -> Option<Value> {
        if !self.renovado {
            return None;
        }
        let mut cfg = original.clone();
        if let Some(obj) = cfg.as_object_mut() {
            obj.insert("refresh_token".into(), Value::String(self.refresh_token.clone()));
            if let Some(t) = &self.access_token {
                obj.insert("access_token".into(), Value::String(t.clone()));
            }
        }
        Some(cfg)
    }

    /// GET com bearer; em 401 renova o token UMA vez e repete.
    pub async fn get_json(
        &mut self,
        http: &reqwest::Client,
        url: &str,
        query: &[(String, String)],
    ) -> Result<Value, ErroFonte> {
        if self.access_token.is_none() {
            self.renovar(http).await?;
        }
        for tentativa in 0..2 {
            let resp = http
                .get(url)
                .bearer_auth(self.access_token.as_deref().unwrap_or_default())
                .query(query)
                .send()
                .await?;
            let status = resp.status();
            if status == reqwest::StatusCode::UNAUTHORIZED && tentativa == 0 {
                self.renovar(http).await?;
                continue;
            }
            if status == reqwest::StatusCode::UNAUTHORIZED {
                return Err(ErroFonte::Autenticacao(format!("{url} recusou o token renovado")));
            }
            if !status.is_success() {
                let corpo = resp.text().await.unwrap_or_default();
                return Err(ErroFonte::Api(format!("GET {url} → HTTP {status}: {}", corpo.chars().take(300).collect::<String>())));
            }
            return Ok(resp.json().await?);
        }
        unreachable!("o laço sempre retorna")
    }
}
