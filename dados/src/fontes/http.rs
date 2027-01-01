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

/// Servidores que as fontes de API podem chamar quando a config troca o endereço padrão.
const HOSTS_DAS_FONTES: &[&str] = &["app.omie.com.br", "api-v2.contaazul.com", "api.contaazul.com", "auth.contaazul.com", "api.bling.com.br", "www.bling.com.br"];

/// Endereços que vêm da config da fonte (`base_url`, `token_url`, qualquer chave `*url`) só podem
/// apontar para o servidor oficial do ERP, em HTTPS, sem porta nem usuário no endereço.
/// `FONTES_HOSTS_EXTRAS` (separados por vírgula) libera outros, para homologação.
pub fn conferir_enderecos(config: &Value) -> Result<(), String> {
    let Some(mapa) = config.as_object() else { return Ok(()) };
    let extras = std::env::var("FONTES_HOSTS_EXTRAS").unwrap_or_default();
    for (chave, valor) in mapa {
        if !chave.to_ascii_lowercase().contains("url") {
            continue;
        }
        let recusa = || format!("o endereço em '{chave}' não é aceito: use o servidor oficial do sistema, em https");
        let Some(texto) = valor.as_str().map(str::trim).filter(|t| !t.is_empty()) else {
            if valor.is_null() || valor.as_str().is_some() {
                continue;
            }
            return Err(recusa());
        };
        let url = reqwest::Url::parse(texto).map_err(|_| recusa())?;
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        let conhecido = HOSTS_DAS_FONTES.contains(&host.as_str()) || extras.split(',').map(str::trim).any(|h| !h.is_empty() && h.eq_ignore_ascii_case(&host));
        let porta_padrao = url.port().is_none_or(|p| p == 443);
        if url.scheme() != "https" || !porta_padrao || !url.username().is_empty() || url.password().is_some() || !conhecido {
            return Err(recusa());
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes_enderecos {
    use serde_json::json;

    use super::conferir_enderecos;

    #[test]
    fn so_o_servidor_oficial_em_https() {
        assert!(conferir_enderecos(&json!({"app_key": "k"})).is_ok());
        assert!(conferir_enderecos(&json!({"base_url": "https://app.omie.com.br/api/v1"})).is_ok());
        assert!(conferir_enderecos(&json!({"token_url": "https://auth.contaazul.com/oauth2/token"})).is_ok());
        for ruim in [
            "http://169.254.169.254/latest/meta-data/",
            "http://127.0.0.1:9",
            "https://127.0.0.1",
            "https://localhost/",
            "http://app.omie.com.br/api/v1",
            "https://app.omie.com.br:8443/api",
            "https://app.omie.com.br@10.0.0.1/",
            "https://usuario:senha@app.omie.com.br/",
            "https://app.omie.com.br.atacante.com/",
            "file:///etc/passwd",
            "nao e url",
        ] {
            assert!(conferir_enderecos(&json!({"base_url": ruim})).is_err(), "{ruim}");
            assert!(conferir_enderecos(&json!({"token_url": ruim})).is_err(), "{ruim}");
        }
        assert!(conferir_enderecos(&json!({"base_url": 7})).is_err());
    }
}
