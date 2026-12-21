//! WhatsApp Business (Cloud API da Meta): envio dos avisos do canal `whatsapp`
//! e leitura de anexos recebidos. Sem as variáveis de ambiente, nada é enviado:
//! o escritório usa o atalho "clique para conversar" (wa.me) com a mensagem pronta.
//!
//! Variáveis: `WHATSAPP_TOKEN`, `WHATSAPP_PHONE_NUMBER_ID` (obrigatórias),
//! `WHATSAPP_TEMPLATE` (padrão `ledvia_pedido`), `WHATSAPP_IDIOMA` (`pt_BR`),
//! `WHATSAPP_API_URL` (padrão `https://graph.facebook.com/v23.0`).
//!
//! Mensagem que inicia conversa precisa de modelo aprovado pela Meta. O modelo
//! esperado tem uma variável no corpo, por exemplo:
//! "{{1}}" (a Ledvia manda a mensagem inteira, numa linha, como a variável).

use serde_json::{Value, json};

use crate::avisos::Enviador;

pub struct EnviadorWhatsapp {
    pub token: String,
    pub phone_number_id: String,
    pub template: String,
    pub idioma: String,
    pub api_url: String,
    pub http: reqwest::Client,
}

impl EnviadorWhatsapp {
    pub fn do_ambiente() -> Option<Self> {
        let var = |n: &str| std::env::var(n).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        Some(Self {
            token: var("WHATSAPP_TOKEN")?,
            phone_number_id: var("WHATSAPP_PHONE_NUMBER_ID")?,
            template: var("WHATSAPP_TEMPLATE").unwrap_or_else(|| "ledvia_pedido".into()),
            idioma: var("WHATSAPP_IDIOMA").unwrap_or_else(|| "pt_BR".into()),
            api_url: var("WHATSAPP_API_URL").unwrap_or_else(|| "https://graph.facebook.com/v23.0".into()).trim_end_matches('/').to_string(),
            http: reqwest::Client::new(),
        })
    }

    async fn postar(&self, corpo: Value) -> Result<(), String> {
        let r = self
            .http
            .post(format!("{}/{}/messages", self.api_url, self.phone_number_id))
            .bearer_auth(&self.token)
            .json(&corpo)
            .timeout(std::time::Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if r.status().is_success() {
            return Ok(());
        }
        let status = r.status();
        let detalhe: Value = r.json().await.unwrap_or_default();
        let msg = detalhe["error"]["message"].as_str().unwrap_or("");
        Err(format!("WhatsApp respondeu {status}{}", if msg.is_empty() { String::new() } else { format!(": {msg}") }))
    }

    /// Texto livre: só vale dentro da janela de 24 h depois de uma mensagem do cliente.
    pub async fn enviar_texto(&self, destino: &str, texto: &str) -> Result<(), String> {
        self.postar(json!({"messaging_product": "whatsapp", "to": destino, "type": "text", "text": {"preview_url": false, "body": texto}})).await
    }

    /// Baixa um anexo recebido (foto ou documento): primeiro o endereço, depois os bytes.
    pub async fn baixar_midia(&self, media_id: &str) -> Result<(String, Vec<u8>), String> {
        let meta: Value = self
            .http
            .get(format!("{}/{media_id}", self.api_url))
            .bearer_auth(&self.token)
            .timeout(std::time::Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let url = meta["url"].as_str().ok_or("mídia sem endereço")?;
        let tipo = meta["mime_type"].as_str().unwrap_or("application/octet-stream").to_string();
        if meta["file_size"].as_u64().is_some_and(|t| t as usize > crate::pedidos::MAX_ANEXO) {
            return Err("arquivo maior que 10 MB".into());
        }
        let bytes = self
            .http
            .get(url)
            .bearer_auth(&self.token)
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .bytes()
            .await
            .map_err(|e| e.to_string())?;
        if bytes.len() > crate::pedidos::MAX_ANEXO {
            return Err("arquivo maior que 10 MB".into());
        }
        Ok((tipo, bytes.to_vec()))
    }
}

impl Enviador for EnviadorWhatsapp {
    fn canal(&self) -> &'static str {
        "whatsapp"
    }
    /// Mensagem de modelo (inicia conversa): o corpo vai como a variável {{1}}.
    async fn enviar(&self, destino: &str, _assunto: &str, corpo: &str) -> Result<(), String> {
        let uma_linha = corpo.split_whitespace().collect::<Vec<_>>().join(" ");
        self.postar(json!({
            "messaging_product": "whatsapp",
            "to": destino,
            "type": "template",
            "template": {
                "name": self.template,
                "language": {"code": self.idioma},
                "components": [{"type": "body", "parameters": [{"type": "text", "text": uma_linha}]}],
            },
        }))
        .await
    }
}

/// Uma mensagem recebida, já extraída do webhook.
#[derive(Debug, Clone, PartialEq)]
pub struct Recebida {
    pub id: String,
    pub de: String,
    pub texto: String,
    /// (id da mídia, nome do arquivo, se houver)
    pub midia: Option<(String, Option<String>)>,
}

/// Mensagens do corpo de um webhook (`entry[].changes[].value.messages[]`).
/// Status de entrega e outros eventos são ignorados.
pub fn mensagens_do_webhook(corpo: &Value) -> Vec<Recebida> {
    let mut saida = Vec::new();
    for entrada in corpo["entry"].as_array().into_iter().flatten() {
        for mudanca in entrada["changes"].as_array().into_iter().flatten() {
            for m in mudanca["value"]["messages"].as_array().into_iter().flatten() {
                let (Some(id), Some(de)) = (m["id"].as_str(), m["from"].as_str()) else { continue };
                let tipo = m["type"].as_str().unwrap_or("");
                let (texto, midia) = match tipo {
                    "text" => (m["text"]["body"].as_str().unwrap_or("").to_string(), None),
                    "image" | "document" => {
                        let b = &m[tipo];
                        let legenda = b["caption"].as_str().unwrap_or("").to_string();
                        (legenda, b["id"].as_str().map(|i| (i.to_string(), b["filename"].as_str().map(str::to_string))))
                    }
                    "button" => (m["button"]["text"].as_str().unwrap_or("").to_string(), None),
                    outro => (format!("(mensagem do tipo {outro}: peça para responder em texto ou pelo link)"), None),
                };
                saida.push(Recebida { id: id.to_string(), de: de.chars().filter(char::is_ascii_digit).collect(), texto, midia });
            }
        }
    }
    saida
}

fn sha256(partes: &[&[u8]]) -> [u8; 32] {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    for p in partes {
        h.update(p);
    }
    h.finalize().into()
}

/// HMAC-SHA256 (RFC 2104).
pub fn hmac_sha256(chave: &[u8], mensagem: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if chave.len() > 64 {
        k[..32].copy_from_slice(&sha256(&[chave]));
    } else {
        k[..chave.len()].copy_from_slice(chave);
    }
    let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    let interno = sha256(&[&ipad, mensagem]);
    sha256(&[&opad, &interno])
}

/// Confere `X-Hub-Signature-256: sha256=<hex>` com o segredo do app (comparação em tempo constante).
pub fn assinatura_valida(segredo_app: &str, corpo: &[u8], cabecalho: Option<&str>) -> bool {
    let Some(hex) = cabecalho.and_then(|c| c.trim().strip_prefix("sha256=")) else { return false };
    let esperado: String = hmac_sha256(segredo_app.as_bytes(), corpo).iter().map(|b| format!("{b:02x}")).collect();
    let recebido = hex.to_ascii_lowercase();
    esperado.len() == recebido.len() && esperado.bytes().zip(recebido.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn hmac_confere_com_o_vetor_da_rfc_4231() {
        let h: String = hmac_sha256(&[0x0b; 20], b"Hi There").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(h, "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        let corpo = br#"{"entry":[]}"#;
        let assinatura = format!("sha256={}", hmac_sha256(b"segredo", corpo).iter().map(|b| format!("{b:02x}")).collect::<String>());
        assert!(assinatura_valida("segredo", corpo, Some(&assinatura)));
        assert!(!assinatura_valida("outro", corpo, Some(&assinatura)));
        assert!(!assinatura_valida("segredo", b"{}", Some(&assinatura)));
        assert!(!assinatura_valida("segredo", corpo, None));
    }

    #[test]
    fn le_texto_foto_e_ignora_status() {
        let corpo = json!({"object": "whatsapp_business_account", "entry": [{"changes": [{"value": {
            "messages": [
                {"id": "wamid.1", "from": "551187654321", "type": "text", "text": {"body": "O PIX foi aporte do sócio"}},
                {"id": "wamid.2", "from": "551187654321", "type": "image", "image": {"id": "m9", "caption": "nota da farinha", "mime_type": "image/jpeg"}},
                {"id": "wamid.3", "from": "551187654321", "type": "sticker", "sticker": {"id": "s"}}
            ],
            "statuses": [{"id": "wamid.0", "status": "delivered"}]
        }}]}]});
        let m = mensagens_do_webhook(&corpo);
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].texto, "O PIX foi aporte do sócio");
        assert_eq!(m[1].midia, Some(("m9".into(), None)));
        assert_eq!(m[1].texto, "nota da farinha");
        assert!(m[2].texto.contains("sticker"));
        assert!(mensagens_do_webhook(&json!({"entry": [{"changes": [{"value": {"statuses": []}}]}]})).is_empty());
    }
}
