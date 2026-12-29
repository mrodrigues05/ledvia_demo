//! Testes com respostas gravadas: XML e JSON FICTÍCIOS, montados aqui, com CNPJ fictício.
//! Nenhuma chamada real ao governo.

use std::io::Write;

use chrono::NaiveDate;
use sqlx::SqlitePool;

use super::certificado::testes::pfx_ficticio;
use super::*;
use crate::pipeline::{criar_cliente, testes::banco};

// empresas fictícias: A é o cliente, B o fornecedor
const A: &str = "90000001000138";
const B: &str = "90000002000182";

fn agora() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(9, 0, 0).unwrap()
}

fn zip(xml: &str) -> String {
    let mut g = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    g.write_all(xml.as_bytes()).unwrap();
    B64.encode(g.finish().unwrap())
}

fn chave(emit: &str, n: u32) -> String {
    format!("352611{emit}55001{n:09}1000000010")
}

fn proc_nfe(emit: &str, dest: &str, n: u32, valor: &str) -> String {
    let ch = chave(emit, n);
    format!(
        "<nfeProc xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"4.00\"><NFe><infNFe Id=\"NFe{ch}\" versao=\"4.00\"><ide><mod>55</mod><serie>1</serie><nNF>{n}</nNF>\
         <dhEmi>2026-11-10T10:00:00-03:00</dhEmi><tpNF>1</tpNF><tpAmb>1</tpAmb></ide><emit><CNPJ>{emit}</CNPJ><xNome>Emitente Fictício</xNome></emit>\
         <dest><CNPJ>{dest}</CNPJ><xNome>Destinatário Fictício</xNome></dest><det nItem=\"1\"><prod><NCM>19059090</NCM><CFOP>5102</CFOP><vProd>{valor}</vProd></prod></det>\
         <total><ICMSTot><vProd>{valor}</vProd><vNF>{valor}</vNF></ICMSTot></total></infNFe></NFe>\
         <protNFe><infProt><chNFe>{ch}</chNFe><cStat>100</cStat></infProt></protNFe></nfeProc>"
    )
}

fn res_nfe(emit: &str, n: u32) -> String {
    format!(
        "<resNFe xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"1.01\"><chNFe>{}</chNFe><CNPJ>{emit}</CNPJ><xNome>Fornecedor Fictício</xNome>\
         <dhEmi>2026-11-12T08:00:00-03:00</dhEmi><tpNF>1</tpNF><vNF>800.00</vNF><cSitNFe>1</cSitNFe></resNFe>",
        chave(emit, n)
    )
}

fn cancelamento(ch: &str) -> String {
    format!("<procEventoNFe xmlns=\"http://www.portalfiscal.inf.br/nfe\"><evento><infEvento Id=\"ID110111{ch}01\"><chNFe>{ch}</chNFe><tpEvento>110111</tpEvento></infEvento></evento></procEventoNFe>")
}

fn ret(c_stat: &str, ult: u64, max: u64, docs: &[(u64, &str, String)]) -> String {
    let lote: String = docs.iter().map(|(nsu, schema, xml)| format!("<docZip NSU=\"{nsu:015}\" schema=\"{schema}\">{}</docZip>", zip(xml))).collect();
    let lote = if lote.is_empty() { String::new() } else { format!("<loteDistDFeInt>{lote}</loteDistDFeInt>") };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><soap:Envelope xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\"><soap:Body>\
         <nfeDistDFeInteresseResponse xmlns=\"http://www.portalfiscal.inf.br/nfe/wsdl/NFeDistribuicaoDFe\"><nfeDistDFeInteresseResult>\
         <retDistDFeInt xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"1.01\"><tpAmb>2</tpAmb><verAplic>1</verAplic><cStat>{c_stat}</cStat>\
         <xMotivo>Motivo fictício</xMotivo><dhResp>2026-12-01T09:00:00-03:00</dhResp><ultNSU>{ult:015}</ultNSU><maxNSU>{max:015}</maxNSU>{lote}\
         </retDistDFeInt></nfeDistDFeInteresseResult></nfeDistDFeInteresseResponse></soap:Body></soap:Envelope>"
    )
}

fn nfse_nacional(prest: &str, toma: &str, valor: &str) -> String {
    let ch = format!("3550308{prest}000000000000015{}", "1".repeat(9));
    format!(
        "<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.00\"><infNFSe Id=\"NFS{ch}\"><nNFSe>15</nNFSe><cStat>100</cStat><emit><CNPJ>{prest}</CNPJ><xNome>PRESTADOR FICTÍCIO</xNome></emit>\
         <DPS><infDPS><tpAmb>1</tpAmb><dhEmi>2026-11-05T08:00:00-03:00</dhEmi><prest><CNPJ>{prest}</CNPJ></prest><toma><CNPJ>{toma}</CNPJ><xNome>TOMADOR FICTÍCIO</xNome></toma>\
         <serv><cServ><cTribNac>140101</cTribNac></cServ></serv><valores><vServPrest><vServ>{valor}</vServ></vServPrest><trib><tribMun><tpRetISSQN>2</tpRetISSQN></tribMun></trib></valores></infDPS></DPS></infNFSe></NFSe>"
    )
}

async fn cenario() -> (SqlitePool, tempfile::TempDir, Cofre, i64) {
    let (pool, d) = banco().await;
    let cofre = Cofre::com_chave(&[3; 32]);
    let cli = criar_cliente(&pool, "Padaria Fictícia", Some(A), None, None).await.unwrap().id;
    let pfx = pfx_ficticio(&format!("PADARIA FICTICIA LTDA:{A}"), (2027, 6, 30), "segredo");
    salvar_certificado(&pool, &cofre, cli, EnvioCertificado { pfx: &pfx, senha: "segredo", uf: "SP", quem: "socio@ficticio.test" }, agora().date()).await.unwrap();
    (pool, d, cofre, cli)
}

async fn contar(pool: &SqlitePool, sql: &str, cli: i64) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string())).bind(cli).fetch_one(pool).await.unwrap()
}

fn pessoa() -> Quem {
    Quem { usuario_id: None, nome: "contador@ficticio.test".into() }
}

#[tokio::test]
async fn certificado_guardado_cifrado_so_com_o_que_a_tela_pode_ver() {
    let (pool, _d, cofre, cli) = cenario().await;
    let e = estado(&pool, cli, agora().date()).await.unwrap();
    let c = e.certificado.unwrap();
    assert_eq!((c.titular.as_str(), c.documento.as_str(), c.valido_ate.as_str(), c.uf.as_str()), ("PADARIA FICTICIA LTDA", A, "2027-06-30", "SP"));
    assert!(!c.vence_logo && !c.vencido);
    let json = serde_json::to_string(&e.servicos).unwrap() + &serde_json::to_string(&c).unwrap();
    assert!(!json.contains("PRIVATE") && !json.contains("segredo"));
    let guardado: String = sqlx::query_scalar("SELECT identidade_cifrada FROM certificados_cliente WHERE cliente_id = ?").bind(cli).fetch_one(&pool).await.unwrap();
    assert!(!guardado.contains("PRIVATE KEY"));
    assert!(cofre.decifrar(&guardado).unwrap()["pem"].as_str().unwrap().contains("PRIVATE KEY"));
    // aviso de vencimento a 30 dias
    let perto = certificado(&pool, cli, NaiveDate::from_ymd_opt(2027, 6, 1).unwrap()).await.unwrap().unwrap();
    assert!(perto.vence_logo && perto.dias_para_vencer == 29);
    assert!(certificado(&pool, cli, NaiveDate::from_ymd_opt(2027, 7, 1).unwrap()).await.unwrap().unwrap().vencido);
    assert!(remover_certificado(&pool, cli).await.unwrap());
    assert!(estado(&pool, cli, agora().date()).await.unwrap().certificado.is_none());
}

#[tokio::test]
async fn recusa_certificado_de_outro_cnpj_vencido_ou_sem_uf() {
    let (pool, _d) = banco().await;
    let cofre = Cofre::com_chave(&[3; 32]);
    let cli = criar_cliente(&pool, "Padaria Fictícia", Some(A), None, None).await.unwrap().id;
    let hoje = agora().date();
    let env = |pfx: &'static [u8], uf: &'static str| EnvioCertificado { pfx, senha: "x", uf, quem: "a" };
    let outro: &'static [u8] = Box::leak(pfx_ficticio(&format!("OUTRA:{B}"), (2027, 1, 1), "x").into_boxed_slice());
    let velho: &'static [u8] = Box::leak(pfx_ficticio(&format!("PADARIA:{A}"), (2026, 1, 1), "x").into_boxed_slice());
    let msg = |r: Result<InfoCertificado, ErroNotasGov>| r.unwrap_err().to_string();
    assert!(msg(salvar_certificado(&pool, &cofre, cli, env(outro, "SP"), hoje).await).contains("outro CNPJ"));
    assert!(msg(salvar_certificado(&pool, &cofre, cli, env(velho, "SP"), hoje).await).contains("venceu em 01/01/2026"));
    assert!(msg(salvar_certificado(&pool, &cofre, cli, env(outro, "XX"), hoje).await).contains("UF"));
    assert_eq!(contar(&pool, "SELECT COUNT(*) FROM certificados_cliente WHERE cliente_id = ?", cli).await, 0);
}

#[tokio::test]
async fn nfe_entra_pelo_leitor_de_sempre_sem_duplicar_e_respeita_a_hora() {
    let (pool, _d, cofre, cli) = cenario().await;
    // a nota 1 o escritório já tinha enviado à mão
    let fonte = pipeline::fonte_de_arquivo(&pool, &cofre, cli, "nfe_xml", fontes::plugin("nfe_xml").unwrap().nome).await.unwrap();
    pipeline::ingerir(&pool, &cofre, fonte.id, Entrada::Arquivos { arquivos: vec![("1.xml".into(), proc_nfe(A, B, 1, "100.00").into_bytes())] }).await.unwrap();

    let t = TransporteGravado::default();
    t.gravar_nfe(200, ret("138", 3, 4, &[(1, "procNFe_v4.00.xsd", proc_nfe(A, B, 1, "100.00")), (2, "procNFe_v4.00.xsd", proc_nfe(A, B, 2, "250.00")), (3, "resNFe_v1.01.xsd", res_nfe(B, 9))]));
    t.gravar_nfe(200, ret("138", 4, 4, &[(4, "procEventoNFe_v1.00.xsd", cancelamento(&chave(A, 2)))]));
    let r = buscar(&pool, &cofre, &t, cli, "nfe", &pessoa(), agora()).await.unwrap();
    assert_eq!(r.erro, None, "{}", r.mensagem);
    assert_eq!((r.documentos, r.resumos_novos), (4, 1));
    assert_eq!(r.notas_novas, 2, "nota 2 e o cancelamento; a nota 1 já estava");
    let pedidos = t.pedidos.lock().unwrap().clone();
    assert!(pedidos[0].contains("<ultNSU>000000000000000</ultNSU>") && pedidos[0].contains("<cUFAutor>35</cUFAutor>") && pedidos[0].contains(&format!("<CNPJ>{A}</CNPJ>")));
    assert!(pedidos[1].contains("<ultNSU>000000000000003</ultNSU>"));
    assert_eq!(contar(&pool, "SELECT COUNT(DISTINCT id_externo) FROM registros_brutos WHERE cliente_id = ? AND entidade = 'nfe'", cli).await, 2);
    // a mesma fonte do XML enviado à mão
    assert_eq!(contar(&pool, "SELECT COUNT(*) FROM fontes WHERE cliente_id = ?", cli).await, 1);

    let e = estado(&pool, cli, agora().date()).await.unwrap();
    let s = &e.servicos[0];
    assert_eq!((s.ultimo_nsu.as_str(), s.notas_total, s.resumos_total), ("000000000000004", 2, 1));
    assert_eq!(e.resumos_pendentes, 1);
    // o uso ficou na auditoria, com quem e para quê
    let (email, detalhe): (String, String) =
        sqlx::query_as("SELECT usuario_email, detalhe FROM auditoria WHERE cliente_id = ? AND metodo = 'USO'").bind(cli).fetch_one(&pool).await.unwrap();
    assert_eq!(email, "contador@ficticio.test");
    assert!(detalhe.contains("NF-e"));

    // tudo lido: o governo pede 1 hora; antes disso, nem pergunta
    let antes = buscar(&pool, &cofre, &t, cli, "nfe", &pessoa(), agora() + Duration::minutes(20)).await.unwrap_err().to_string();
    assert!(antes.contains("1 hora") && antes.contains("40 min"), "{antes}");
    assert_eq!(t.pedidos.lock().unwrap().len(), 2);
    t.gravar_nfe(200, ret("137", 4, 4, &[]));
    let r = buscar(&pool, &cofre, &t, cli, "nfe", &pessoa(), agora() + Duration::hours(2)).await.unwrap();
    assert_eq!((r.notas_novas, r.erro.as_deref()), (0, None));
    assert!(r.mensagem.contains("nenhuma nota nova"));
    assert!(t.pedidos.lock().unwrap()[2].contains("<ultNSU>000000000000004</ultNSU>"));
}

#[tokio::test]
async fn erros_em_portugues_e_o_nsu_nao_anda() {
    let (pool, _d, cofre, cli) = cenario().await;
    let t = TransporteGravado::default();
    t.nfe.lock().unwrap().push_back(Err(ErroTransporte::Certificado("a SEFAZ recusou o certificado (HTTP 403). Confira".into())));
    let r = buscar(&pool, &cofre, &t, cli, "nfe", &pessoa(), agora()).await.unwrap();
    assert!(r.erro.unwrap().contains("recusou o certificado"));
    t.gravar_nfe(200, ret("656", 0, 0, &[]));
    let r = buscar(&pool, &cofre, &t, cli, "nfe", &pessoa(), agora() + Duration::hours(3)).await.unwrap();
    assert!(r.erro.unwrap().contains("pausa por excesso"));
    t.gravar_nfe(200, ret("589", 0, 0, &[]));
    let r = buscar(&pool, &cofre, &t, cli, "nfe", &pessoa(), agora() + Duration::hours(5)).await.unwrap();
    assert_eq!(r.erro.as_deref(), Some("a SEFAZ respondeu: Motivo fictício (código 589)"));
    let e = estado(&pool, cli, agora().date()).await.unwrap();
    assert_eq!(e.servicos[0].ultimo_nsu, "0");
    assert!(e.servicos[0].ultimo_erro.as_deref().unwrap().contains("589"));
    // sem certificado, a busca nem começa
    remover_certificado(&pool, cli).await.unwrap();
    assert!(buscar(&pool, &cofre, &t, cli, "nfe", &pessoa(), agora() + Duration::hours(9)).await.unwrap_err().to_string().contains("envie o certificado"));
}

#[tokio::test]
async fn nfse_nacional_entra_e_a_busca_diaria_reserva_cada_servico() {
    let (pool, _d, cofre, cli) = cenario().await;
    let t = TransporteGravado::default();
    let lote = serde_json::json!({
        "StatusProcessamento": "DOCUMENTOS_LOCALIZADOS",
        "LoteDFe": [{"NSU": 1, "ChaveAcesso": "X", "TipoDocumento": "NFSE", "ArquivoXml": zip(&nfse_nacional(A, B, "1200.00"))}]
    });
    t.gravar_nfse(200, lote.to_string());
    t.gravar_nfe(200, ret("137", 0, 0, &[]));
    let feitas = executar_pendentes(&pool, &cofre, &t, agora()).await.unwrap();
    assert_eq!(feitas.len(), 2);
    let nfse = feitas.iter().find(|r| r.servico == "nfse").unwrap();
    assert_eq!((nfse.notas_novas, nfse.erro.as_deref()), (1, None), "{}", nfse.mensagem);
    assert_eq!(contar(&pool, "SELECT COUNT(*) FROM registros_brutos WHERE cliente_id = ? AND entidade = 'nfse'", cli).await, 1);
    let (quem, detalhe): (String, String) =
        sqlx::query_as("SELECT usuario_email, detalhe FROM auditoria WHERE cliente_id = ? AND caminho = 'certificado:nfse'").bind(cli).fetch_one(&pool).await.unwrap();
    assert_eq!(quem, "agendador");
    assert!(detalhe.contains("busca diária"));
    // na próxima volta (1 minuto depois) ninguém é buscado de novo
    assert!(executar_pendentes(&pool, &cofre, &t, agora() + Duration::minutes(1)).await.unwrap().is_empty());
    // no dia seguinte, sim
    t.gravar_nfse(404, "");
    t.gravar_nfe(200, ret("137", 0, 0, &[]));
    assert_eq!(executar_pendentes(&pool, &cofre, &t, agora() + Duration::hours(25)).await.unwrap().len(), 2);
    assert!(t.pedidos.lock().unwrap().contains(&"nfse:1".to_string()));
}

#[test]
fn documento_que_nao_abre_ou_incha_nao_passa() {
    assert!(abrir_documento("não é base64").is_err());
    assert!(abrir_documento(&B64.encode(b"sem gzip")).is_err());
    assert_eq!(abrir_documento(&zip("<a>ok</a>")).unwrap(), "<a>ok</a>");
}
