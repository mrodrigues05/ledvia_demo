//! Calculadora pública da decisão do Simples, em WebAssembly.
//!
//! Leva só a conta da reforma do `motor` (o leitor de planilhas fica de fora),
//! para a página pública abrir rápido. A página lê os XML no navegador e manda
//! as notas para cá: nada sai do computador de quem usa.
//!
//! Interface: `chamar(ptr, len)` com `{"op": "janela" | "carteira", "hoje": "AAAA-MM-DD", ...}`
//! devolve um ponteiro para `[u32 tamanho][JSON]` com `{"ok": true, "valor": ...}`
//! ou `{"ok": false, "erro": "..."}`.

use motor::reforma::{EmpresaCalculadora, Parametros, calcular_carteira, proxima_janela};
use serde_json::{Value, json};

/// Executa uma operação: JSON entra, JSON sai.
pub fn executar(entrada: &[u8]) -> Value {
    let r = serde_json::from_slice::<Value>(entrada).map_err(|e| format!("JSON inválido: {e}")).and_then(|v| operar(&v));
    match r {
        Ok(valor) => json!({ "ok": true, "valor": valor }),
        Err(erro) => json!({ "ok": false, "erro": erro }),
    }
}

fn hoje(v: &Value) -> Result<chrono::NaiveDate, String> {
    let t = v.get("hoje").and_then(Value::as_str).ok_or("falta \"hoje\" (AAAA-MM-DD)")?;
    let mut p = t.splitn(3, '-').map(|x| x.parse::<u32>().ok());
    match (p.next().flatten(), p.next().flatten(), p.next().flatten()) {
        (Some(a), Some(m), Some(d)) => chrono::NaiveDate::from_ymd_opt(a as i32, m, d).ok_or(format!("data inválida: {t}")),
        _ => Err(format!("data inválida: {t}")),
    }
}

fn operar(v: &Value) -> Result<Value, String> {
    let hoje = hoje(v)?;
    let valor = match v.get("op").and_then(Value::as_str) {
        Some("janela") => serde_json::to_value(proxima_janela(hoje)),
        Some("carteira") => {
            let empresas: Vec<EmpresaCalculadora> =
                serde_json::from_value(v.get("empresas").cloned().unwrap_or(json!([]))).map_err(|e| format!("\"empresas\" inválido: {e}"))?;
            let parametros = match v.get("parametros") {
                Some(p) if !p.is_null() => serde_json::from_value(p.clone()).map_err(|e| format!("\"parametros\" inválido: {e}"))?,
                _ => Parametros::default(),
            };
            serde_json::to_value(calcular_carteira(&empresas, hoje, parametros))
        }
        _ => return Err("op desconhecida: use \"janela\" ou \"carteira\"".into()),
    };
    valor.map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
mod interface {
    #[unsafe(no_mangle)]
    pub extern "C" fn alocar(n: usize) -> *mut u8 {
        let mut v = Vec::<u8>::with_capacity(n);
        let p = v.as_mut_ptr();
        std::mem::forget(v);
        p
    }

    /// # Safety
    /// `p` e `n` vêm de `alocar` (ou de uma resposta de `chamar`, com 4 + tamanho).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn liberar(p: *mut u8, n: usize) {
        unsafe { drop(Vec::from_raw_parts(p, 0, n)) };
    }

    /// # Safety
    /// `p` aponta para `n` bytes de JSON alocados com `alocar`; a função os libera.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn chamar(p: *mut u8, n: usize) -> *mut u8 {
        let entrada = unsafe { Vec::from_raw_parts(p, n, n) };
        let corpo = serde_json::to_vec(&super::executar(&entrada)).unwrap_or_default();
        let mut saida = Vec::with_capacity(4 + corpo.len());
        saida.extend_from_slice(&(corpo.len() as u32).to_le_bytes());
        saida.extend_from_slice(&corpo);
        let mut saida = std::mem::ManuallyDrop::new(saida.into_boxed_slice());
        saida.as_mut_ptr()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn janela_e_carteira() {
        let r = executar(br#"{"op":"janela","hoje":"2026-12-25"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["valor"]["abre"], "2027-03-01");
        assert_eq!(r["valor"]["dias"], 66);

        let entrada = json!({
            "op": "carteira",
            "hoje": "2026-12-25",
            "empresas": [{
                "chave": "12345678000190", "nome": "Loja", "anexo": "I", "compras": 100000.0,
                "vendas": [
                    {"data": "2026-11-05", "documento": "98765432000110", "valor": 400000.0},
                    {"data": "2026-10-05", "documento": "12345678900", "nome": "Fulano", "valor": 200000.0}
                ]
            }]
        });
        let r = executar(entrada.to_string().as_bytes());
        assert_eq!(r["ok"], true, "{r}");
        let l = &r["valor"]["itens"][0];
        // CNPJ sem o regime não conta como quem toma crédito; o contador diz a parte
        assert_eq!((&l["vendas"]["empresas"], &l["vendas"]["desconhecidas"], &l["a_confirmar"]), (&json!(0.0), &json!(400000.0), &json!(400000.0)));
        let mut confirmada = entrada.clone();
        confirmada["empresas"][0]["parte_com_credito"] = json!(0.25);
        let c = executar(confirmada.to_string().as_bytes());
        assert_eq!(c["valor"]["itens"][0]["vendas"], json!({"empresas": 100000.0, "sem_credito": 500000.0, "desconhecidas": 0.0}));
        assert_eq!(l["rbt12_origem"], "notas_anualizado");
        assert!(l["decisao"]["indicacao"].is_string());
        assert_eq!(r["valor"]["totais"]["clientes_simples"], 1);
    }

    #[test]
    fn erros_claros() {
        assert_eq!(executar(b"{")["ok"], false);
        assert!(executar(br#"{"op":"janela"}"#)["erro"].as_str().unwrap().contains("hoje"));
        assert!(executar(br#"{"op":"janela","hoje":"2026-13-01"}"#)["erro"].as_str().unwrap().contains("inválida"));
        assert!(executar(br#"{"op":"x","hoje":"2026-12-25"}"#)["erro"].as_str().unwrap().contains("op"));
        assert!(executar(br#"{"op":"carteira","hoje":"2026-12-25","empresas":[{"nome":1}]}"#)["erro"].as_str().unwrap().contains("empresas"));
    }
}
