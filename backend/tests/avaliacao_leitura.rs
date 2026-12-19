//! A leitura por regras não pode piorar: compara com a linha de base guardada.
//! Para ver o relatório: `cargo test -p backend --test avaliacao_leitura -- --nocapture`.

use std::path::Path;

use backend::avaliacao_leitura::avaliar_regras;
use serde_json::Value;

#[test]
fn leitura_por_regras_nao_piora() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../avaliacao");
    let r = avaliar_regras(&raiz.join("planilhas")).unwrap();
    println!("{}", r.texto());
    assert_eq!(r.arquivos, 12);
    let base: Value = serde_json::from_slice(&std::fs::read(raiz.join("linha_de_base_regras.json")).unwrap()).unwrap();
    let arquivos_corretos: Vec<&str> = base["arquivos_corretos"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    for a in &arquivos_corretos {
        let n = r.notas.iter().find(|n| n.arquivo == *a).unwrap();
        assert!(n.correto, "{a} era lido certo e deixou de ser: {:?}", n.problemas);
    }
    assert!(r.meses_certos as u64 >= base["meses_certos"].as_u64().unwrap(), "meses certos caíram: {}", r.meses_certos);
    assert!(r.grupos_certos as u64 >= base["grupos_certos"].as_u64().unwrap(), "grupos certos caíram: {}", r.grupos_certos);
}

#[test]
fn gabarito_bate_com_ele_mesmo() {
    // sanidade do conjunto: totais = soma dos meses
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../avaliacao/planilhas");
    for (g, _) in backend::avaliacao_leitura::conjunto(&raiz).unwrap() {
        for e in &g.empresas {
            assert_eq!(e.receita, e.meses.values().map(|t| t.receita).sum::<i64>(), "{}", g.arquivo);
            assert_eq!(e.despesa, e.meses.values().map(|t| t.despesa).sum::<i64>(), "{}", g.arquivo);
        }
    }
}
