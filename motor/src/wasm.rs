//! Interface WebAssembly do motor, sem dependências: JSON entra, JSON sai.
//!
//! A página chama `chamar(ptr, len)` com `{"op": ..., ...}` e recebe um ponteiro
//! para `[u32 tamanho][JSON]` com `{"ok": true, "valor": ...}` ou
//! `{"ok": false, "erro": "..."}`. Arquivos e livros ficam guardados aqui
//! dentro (por id) para não atravessar a fronteira a cada consulta.

use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{Value, json};

use crate::livro::{Filtro, Livro};
use crate::planilha::{self, Arquivo, Classe, Leitura, Mapeamento};
use crate::simulacao::Cenario;

#[derive(Default)]
struct Estado {
    arquivos: HashMap<i64, Arquivo>,
    leituras: HashMap<i64, Leitura>,
    livros: HashMap<i64, Livro>,
    proximo: i64,
}

thread_local! {
    static ESTADO: RefCell<Estado> = RefCell::new(Estado::default());
    static BYTES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn alocar(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `p` e `n` vêm de `alocar` (ou de uma resposta de `chamar`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn liberar(p: *mut u8, n: usize) {
    unsafe { drop(Vec::from_raw_parts(p, 0, n)) };
}

/// Guarda os bytes de um arquivo para a próxima operação "ler".
/// # Safety
/// `p` aponta para `n` bytes alocados com `alocar`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn entregar_bytes(p: *mut u8, n: usize) {
    let v = unsafe { Vec::from_raw_parts(p, n, n) };
    BYTES.with(|b| *b.borrow_mut() = v);
}

/// # Safety
/// `p` aponta para `n` bytes de JSON alocados com `alocar`; o motor os libera.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chamar(p: *mut u8, n: usize) -> *mut u8 {
    let entrada = unsafe { Vec::from_raw_parts(p, n, n) };
    let resposta = match serde_json::from_slice::<Value>(&entrada) {
        Ok(v) => match executar(&v) {
            Ok(valor) => json!({ "ok": true, "valor": valor }),
            Err(e) => json!({ "ok": false, "erro": e }),
        },
        Err(e) => json!({ "ok": false, "erro": format!("JSON inválido: {e}") }),
    };
    let corpo = serde_json::to_vec(&resposta).unwrap_or_default();
    let mut saida = Vec::with_capacity(4 + corpo.len());
    saida.extend_from_slice(&(corpo.len() as u32).to_le_bytes());
    saida.extend_from_slice(&corpo);
    let mut saida = std::mem::ManuallyDrop::new(saida.into_boxed_slice());
    saida.as_mut_ptr()
}

fn texto<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v.get(k).and_then(Value::as_str).ok_or(format!("falta \"{k}\""))
}

fn id(v: &Value, k: &str) -> Result<i64, String> {
    v.get(k).and_then(Value::as_i64).ok_or(format!("falta \"{k}\""))
}

fn de<T: serde::de::DeserializeOwned>(v: &Value, k: &str) -> Result<T, String> {
    serde_json::from_value(v.get(k).cloned().unwrap_or(Value::Null)).map_err(|e| format!("\"{k}\" inválido: {e}"))
}

fn val<T: serde::Serialize>(t: T) -> Result<Value, String> {
    serde_json::to_value(t).map_err(|e| e.to_string())
}

fn executar(v: &Value) -> Result<Value, String> {
    let op = texto(v, "op")?;
    ESTADO.with(|e| {
        let mut e = e.borrow_mut();
        match op {
            "ler" => {
                let bytes = BYTES.with(|b| std::mem::take(&mut *b.borrow_mut()));
                let arq = planilha::ler(texto(v, "nome")?, &bytes)?;
                e.proximo += 1;
                let aid = e.proximo;
                let abas: Vec<Value> = arq
                    .abas
                    .iter()
                    .map(|a| json!({ "nome": a.nome, "linhas": a.linhas.len(), "colunas": a.linhas.iter().map(Vec::len).max().unwrap_or(0) }))
                    .collect();
                let amostra = planilha::amostra(&arq, v.get("por_aba").and_then(Value::as_u64).unwrap_or(45) as usize);
                e.arquivos.insert(aid, arq);
                Ok(json!({ "arquivo": aid, "abas": abas, "amostra": amostra }))
            }
            "aplicar" => {
                let aid = id(v, "arquivo")?;
                let m: Mapeamento = de(v, "mapeamento")?;
                let arq = e.arquivos.get(&aid).ok_or("arquivo não encontrado")?;
                let l = planilha::aplicar(arq, &m)?;
                let resumo = json!({
                    "lidas": l.linhas.len(),
                    "percorridas": l.percorridas,
                    "descartes": l.descartes,
                    "chaves": l.chaves,
                    "empresas": l.empresas,
                    "previa": l.linhas.iter().take(8).collect::<Vec<_>>(),
                });
                e.leituras.insert(aid, l);
                Ok(resumo)
            }
            "montar" => {
                let aid = id(v, "arquivo")?;
                let classes: HashMap<String, Classe> = de(v, "classes")?;
                let l = e.leituras.get(&aid).ok_or("aplique o mapeamento antes")?;
                let fonte = v.get("fonte").and_then(Value::as_str).unwrap_or("planilha").to_string();
                let mut ms = planilha::montar(l, &classes, id(v, "primeiro_id").unwrap_or(1));
                for m in ms.iter_mut() {
                    for lanc in m.livro.lancamentos.iter_mut() {
                        lanc.fonte = fonte.clone();
                    }
                }
                val(ms)
            }
            "esquecer_arquivo" => {
                let aid = id(v, "arquivo")?;
                e.arquivos.remove(&aid);
                e.leituras.remove(&aid);
                Ok(Value::Null)
            }
            "definir_livro" => {
                let livro: Livro = de(v, "livro")?;
                e.livros.insert(id(v, "id")?, livro);
                Ok(Value::Null)
            }
            "remover_livro" => {
                e.livros.remove(&id(v, "id")?);
                Ok(Value::Null)
            }
            // resposta da IA contra as regras de comportamento (`regras_ia`), no mesmo caminho do servidor
            "revisar_resposta" => {
                let ctx = contexto_ia(v);
                let r = crate::regras_ia::revisar(texto(v, "texto")?, &ctx);
                Ok(json!({"refazer": r.refazer(), "texto": r.texto, "correcao": crate::regras_ia::pedido_de_correcao(&r.regras),
                          "segurado": crate::regras_ia::texto_segurado(&r.regras), "verificacao": r}))
            }
            // resposta do motor: só os avisos de contexto (mês em prévia, outro cliente)
            "rotular_resposta" => {
                let r = crate::regras_ia::rotular(texto(v, "texto")?, Default::default(), &contexto_ia(v));
                Ok(json!(r.texto))
            }
            "regras_ia" => Ok(json!({"assistente": crate::regras_ia::para_prompt(), "fechamento": crate::regras_ia::para_prompt_do_fechamento()})),
            "calcular" => {
                let itens: Vec<(String, String)> = de(v, "itens")?;
                val(crate::calculadora::avaliar_lote(&itens))
            }
            "conferir_explicacao" => {
                let e: crate::explicacao::Explicacao = de(v, "explicacao")?;
                let m: crate::metricas::MetricasFechamento = de(v, "metricas")?;
                val(crate::explicacao::conferir_explicacao(&e, &m))
            }
            "revisar_explicacao" => {
                let e: crate::explicacao::Explicacao = de(v, "explicacao")?;
                let m: crate::metricas::MetricasFechamento = de(v, "metricas")?;
                let r = crate::regras_ia::revisar_explicacao(&e, &m, &contexto_ia(v));
                Ok(json!({"correcao": crate::regras_ia::pedido_de_correcao(&r.regras), "verificacao": r}))
            }
            "formulas" => val(crate::formulas::FORMULAS),
            "regras" => val(crate::regras::pacote(texto(v, "hoje")?)),
            "tipo_pela_regra" => Ok(json!(planilha::tipo_pela_regra(texto(v, "nome")?))),
            "sugerir" => {
                let arq = e.arquivos.get(&id(v, "arquivo")?).ok_or("arquivo não encontrado")?;
                val(planilha::sugerir(arq))
            }
            _ => {
                let livro = e.livros.get(&id(v, "id")?).ok_or("empresa não encontrada")?;
                consultar(livro, op, v)
            }
        }
    })
}

/// O que a conferência das regras da IA precisa saber da conversa.
fn contexto_ia(v: &Value) -> crate::regras_ia::Contexto {
    let lista = |k: &str| -> Vec<String> { v.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
    let mut c = crate::regras_ia::Contexto::novo(v.get("hoje").and_then(Value::as_str).and_then(|h| h.get(..7)).unwrap_or("2100-01"));
    c.cliente = v.get("cliente").and_then(Value::as_str).map(String::from);
    c.varios_clientes = c.cliente.is_none();
    c.outros_clientes = lista("outros_clientes");
    c.meses_aprovados = lista("aprovados").into_iter().collect();
    c.meses_consultados = lista("consultados").into_iter().collect();
    lista("anteriores").iter().for_each(|t| c.resposta_anterior(t));
    lista("perguntas").iter().for_each(|t| c.pergunta(t));
    lista("lido").iter().for_each(|t| c.fonte(t));
    for f in v.get("ferramentas").and_then(Value::as_array).into_iter().flatten() {
        c.ferramenta(f["nome"].as_str().unwrap_or_default(), &f["entrada"], &f["resultado"].to_string(), false);
    }
    c
}

fn consultar(l: &Livro, op: &str, v: &Value) -> Result<Value, String> {
    let hoje = v.get("hoje").and_then(Value::as_str).unwrap_or("2100-01-01");
    let comp = || -> Result<String, String> {
        Ok(match v.get("competencia").and_then(Value::as_str) {
            Some(c) if !c.is_empty() => c.to_string(),
            _ => l.competencia_padrao(hoje),
        })
    };
    let filtro = || -> Result<Filtro, String> { Ok(serde_json::from_value(v.get("filtro").cloned().unwrap_or(json!({}))).unwrap_or_default()) };
    match op {
        "competencias" => val(l.competencias()),
        "competencia_padrao" => Ok(json!(l.competencia_padrao(hoje))),
        "resumo" => val(l.resumo(v.get("competencia").and_then(Value::as_str).filter(|c| !c.is_empty()), hoje)),
        "fechamento" => val(l.fechamento(&comp()?, hoje)),
        // sem IA: "por que o resultado mudou?" pelas causas do motor; null se não for
        "responder_caixa" => {
            if !crate::respostas::entender_caixa(texto(v, "pergunta")?) {
                return Ok(Value::Null);
            }
            let Some(p) = l.caixa_13_semanas() else { return Ok(Value::Null) };
            let (txt, calculados) = crate::respostas::responder_caixa(&p);
            let mut refs = crate::verificador::Referencias::default();
            for x in [serde_json::to_string(&p), serde_json::to_string(&calculados)].into_iter().flatten() {
                refs.adicionar_json(&x);
            }
            let conferencia = crate::verificador::conferir(&txt, &refs);
            Ok(json!({"texto": txt, "semanas": p.semanas.iter().map(|w| json!([w.inicio, w.entradas, w.saidas, w.saldo_final])).collect::<Vec<_>>(), "verificacao": conferencia}))
        }
        "responder_por_que" => {
            let Some(comp) = crate::respostas::entender_por_que(texto(v, "pergunta")?, &l.competencia_padrao(hoje)) else { return Ok(Value::Null) };
            let Some(p) = l.por_que_mudou(&comp) else { return Ok(Value::Null) };
            let (txt, calculados) = crate::respostas::responder_por_que(&p);
            let mut refs = crate::verificador::Referencias::default();
            for x in [serde_json::to_string(&p), serde_json::to_string(&calculados)].into_iter().flatten() {
                refs.adicionar_json(&x);
            }
            let conferencia = crate::verificador::conferir(&txt, &refs);
            Ok(json!({"texto": txt, "competencia": comp, "causas": p.causas, "verificacao": conferencia}))
        }
        // pergunta direta (um indicador, um mês): resposta do motor, sem IA; null se não for
        "responder" => {
            let Some(p) = crate::respostas::entender(texto(v, "pergunta")?, &l.competencia_padrao(hoje)) else { return Ok(Value::Null) };
            let m = l.fechamento(&p.competencia, hoje);
            let ant = crate::util::somar_meses(&p.competencia, -1).map(|c| l.fechamento(&c, hoje));
            let r = crate::respostas::responder(&p, &m, ant.as_ref());
            let mut refs = crate::verificador::Referencias::default();
            for x in [serde_json::to_string(&m), serde_json::to_string(&ant), serde_json::to_string(&r.calculados)].into_iter().flatten() {
                refs.adicionar_json(&x);
            }
            let conferencia = crate::verificador::conferir(&r.texto, &refs);
            Ok(json!({"resposta": r, "verificacao": conferencia}))
        }
        "fpa" => val(l.fpa(&comp()?)),
        // métricas do motor + narrativa por regras (plano B sem IA) + conferência
        "fechamento_regras" => {
            let m = l.fechamento(&comp()?, hoje);
            let nome = v.get("nome").and_then(Value::as_str).unwrap_or(&l.empresa.nome).to_string();
            let mut e = crate::explicacao::explicacao_por_regras(&nome, &m);
            if let Some(mem) = v.get("memoria").filter(|m| !m.is_null()) {
                let lista = |k: &str| -> Vec<String> {
                    mem.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
                };
                let mem = crate::explicacao::Memoria {
                    competencia: mem.get("competencia").and_then(Value::as_str).unwrap_or_default().to_string(),
                    alertas: lista("alertas"),
                    perguntas: lista("perguntas"),
                };
                crate::explicacao::aplicar_memoria(&mut e, &mem);
            }
            let c = crate::explicacao::conferir_explicacao(&e, &m);
            Ok(json!({"metricas": m, "explicacao": e, "verificacao": c, "pendencias_sem_grupo": crate::explicacao::pendencias_sem_grupo(&m)}))
        }
        "simples" => val(l.simples(&comp()?, v.get("folha").and_then(Value::as_f64))?),
        "presumido" => val(l.presumido(&comp()?, hoje)?),
        "mei" => val(l.mei(&comp()?)?),
        "mei_validar" => {
            crate::mei::validar(v.get("atividade").and_then(Value::as_str).filter(|a| !a.is_empty()))?;
            Ok(Value::Null)
        }
        "presumido_validar" => {
            let partes: Vec<crate::presumido::Parte> = de(v, "atividades")?;
            crate::presumido::validar(&partes)?;
            Ok(Value::Null)
        }
        "comparar" => val(l.comparar(&comp()?, hoje)?),
        "comparar_validar" => {
            de::<crate::comparar::Informado>(v, "informado")?.validar()?;
            Ok(Value::Null)
        }
        "simular" => {
            let c: Cenario = de(v, "cenario")?;
            val(l.simular(&comp()?, &c)?)
        }
        "mudou_depois" => val(l.base_do_mes(&comp()?).mudou_depois(&v["metricas"])),
        "ponte" => val(l.ponte(&comp()?)),
        "por_que_mudou" => val(l.por_que_mudou(&comp()?)),
        "caixa_13_semanas" => val(l.caixa_13_semanas().ok_or("sem pagamentos lançados: não há base para prever o caixa")?),
        "recibo" => val(l.recibo(&comp()?, texto(v, "grupo")?, v.get("limite").and_then(Value::as_u64).unwrap_or(100) as usize).ok_or("grupo desconhecido")?),
        "origem" => val(l.origem(id(v, "lancamento")?).ok_or("lançamento não encontrado")?),
        "plano" => val(l.plano_contas()),
        "agrupar" => val(l.agrupar(texto(v, "por")?, &filtro()?, v.get("limite").and_then(Value::as_u64).unwrap_or(15) as usize)?),
        "listar" => {
            let (itens, qtd, total) = l.listar(&filtro()?, v.get("limite").and_then(Value::as_u64).unwrap_or(15) as usize);
            Ok(json!({ "lancamentos": itens, "qtd": qtd, "total": total }))
        }
        "dre" => val(l.dre_mes(&comp()?)),
        // linha da carteira do escritório: resumo do mês + sinais por regra
        "carteira" => {
            let r = l.resumo(None, hoje);
            let fech = v.get("fechamento").and_then(Value::as_str);
            let pend = r.qualidade.sem_categoria + r.qualidade.movimentos_nao_conciliados;
            let s = crate::carteira::sinais(&r.competencia, r.receita, r.resultado, r.margem, r.a_receber_vencido, fech, &[], pend);
            let prioridade: i64 = s.iter().map(|x| if x.tom == "critico" { 3 } else { 1 }).sum();
            Ok(json!({
                "competencia": r.competencia, "receita": r.receita, "resultado": r.resultado, "margem": r.margem,
                "a_receber_vencido": r.a_receber_vencido, "a_pagar_vencido": r.a_pagar_vencido,
                "fechamento": fech, "fontes_com_problema": 0, "sinais": s, "prioridade": prioridade,
            }))
        }
        _ => Err(format!("operação desconhecida: {op}")),
    }
}
