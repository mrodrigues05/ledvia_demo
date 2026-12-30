//! Kit do contador (demanda E2).
//!
//! Gerar:  cargo run -p dados --bin kit_contador -- gerar [pasta]
//!         (padrão: ./kit-contador; com --manter planilha.xlsx, gera de novo sem perder as respostas)
//! Ler:    cargo run -p dados --bin kit_contador -- ler planilha-devolvida.xlsx

use std::path::PathBuf;

use dados::kit_contador::{Kit, ler_respostas, relatorio};

fn main() {
    if let Err(e) = rodar(std::env::args().skip(1).collect()) {
        eprintln!("erro: {e}");
        eprintln!("uso: kit_contador gerar [pasta] [--manter planilha.xlsx] | kit_contador ler planilha.xlsx");
        std::process::exit(1);
    }
}

fn rodar(args: Vec<String>) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("gerar") => {
            let mut pasta = PathBuf::from("kit-contador");
            let mut manter = Vec::new();
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--manter" {
                    let f = args.get(i + 1).ok_or("falta o arquivo depois de --manter")?;
                    manter = ler_respostas(&std::fs::read(f).map_err(|e| format!("{f}: {e}"))?)?;
                    i += 2;
                } else {
                    pasta = PathBuf::from(&args[i]);
                    i += 1;
                }
            }
            let kit = Kit::novo(&chrono::Local::now().format("%d/%m/%Y %H:%M").to_string());
            std::fs::create_dir_all(&pasta).map_err(|e| format!("{}: {e}", pasta.display()))?;
            let xlsx = pasta.join("Ledvia-kit-do-contador.xlsx");
            let pdf = pasta.join("Ledvia-kit-do-contador.pdf");
            std::fs::write(&xlsx, kit.xlsx(&manter).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            std::fs::write(&pdf, kit.pdf()).map_err(|e| e.to_string())?;
            let (_, _, _, total) = dados::kit_contador::minutos(&kit);
            println!("{} regras, {} perguntas de topo, cerca de {total} min.", kit.regras.len(), kit.perguntas.len());
            println!("{}\n{}", xlsx.display(), pdf.display());
            Ok(())
        }
        Some("ler") => {
            let f = args.get(1).ok_or("falta a planilha")?;
            let r = ler_respostas(&std::fs::read(f).map_err(|e| format!("{f}: {e}"))?)?;
            print!("{}", relatorio(&r));
            Ok(())
        }
        _ => Err("comando desconhecido".into()),
    }
}
