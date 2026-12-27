//! Marca do escritório no relatório do cliente: nome e logo.
//!
//! O logo entra só em PNG ou JPEG, reconhecido pelo conteúdo. O que guardamos é uma cópia
//! limpa: só os blocos que desenham a imagem, sem metadados (local da foto, autor, comentários)
//! e sem nada depois do fim dela.

use serde::Serialize;
use sqlx::SqlitePool;

pub const MAX_BYTES: usize = 500 * 1024;
pub const MAX_LADO: u32 = 2000;
pub const MIN_LADO: u32 = 16;
pub const MAX_NOME: usize = 80;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marca {
    /// O nome que sai no relatório.
    pub nome: String,
    /// O nome do cadastro, usado quando o escritório não escolhe outro.
    pub nome_padrao: String,
    pub logo: Option<LogoInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LogoInfo {
    pub largura: u32,
    pub altura: u32,
    /// Muda quando o arquivo muda.
    pub versao: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Logo {
    pub bytes: Vec<u8>,
    pub tipo: &'static str,
    pub largura: u32,
    pub altura: u32,
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum ErroLogo {
    #[error("envie o logo em PNG ou JPEG (SVG e outros formatos não são aceitos)")]
    Formato,
    #[error("o arquivo da imagem está incompleto ou com defeito; salve de novo em PNG ou JPEG")]
    Defeito,
    #[error("o logo tem mais de {} KB; reduza a imagem e envie de novo", MAX_BYTES / 1024)]
    Pesado,
    #[error("o logo tem {0} x {1} pixels; use de {MIN_LADO} a {MAX_LADO} pixels em cada lado")]
    Dimensao(u32, u32),
}

/// Confere o conteúdo (não a extensão nem o tipo declarado) e devolve a cópia limpa.
pub fn conferir_logo(b: &[u8]) -> Result<Logo, ErroLogo> {
    if b.len() > MAX_BYTES {
        return Err(ErroLogo::Pesado);
    }
    let (tipo, lido) = if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("image/png", limpar_png(b))
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ("image/jpeg", limpar_jpeg(b))
    } else {
        return Err(ErroLogo::Formato);
    };
    let (bytes, largura, altura) = lido.ok_or(ErroLogo::Defeito)?;
    if [largura, altura].iter().any(|l| !(MIN_LADO..=MAX_LADO).contains(l)) {
        return Err(ErroLogo::Dimensao(largura, altura));
    }
    Ok(Logo { bytes, tipo, largura, altura })
}

/// Percorre os blocos do PNG até o IEND. `None` = estrutura inválida.
fn limpar_png(b: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    const FICAM: [&[u8]; 9] = [b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP"];
    let n = |p: usize| Some(u32::from_be_bytes(b.get(p..p + 4)?.try_into().ok()?));
    let mut saida = b[..8].to_vec();
    let (mut p, mut lado, mut pixels) = (8usize, None, false);
    loop {
        let tamanho = n(p)? as usize;
        let tipo = b.get(p + 4..p + 8)?;
        let bloco = b.get(p..p.checked_add(tamanho)?.checked_add(12)?)?;
        if lado.is_none() {
            if tipo != b"IHDR" || tamanho != 13 {
                return None;
            }
            lado = Some((n(p + 8)?, n(p + 12)?));
        }
        pixels |= tipo == b"IDAT";
        if FICAM.contains(&tipo) {
            saida.extend_from_slice(bloco);
        }
        if tipo == b"IEND" {
            let (l, a) = lado?;
            return pixels.then_some((saida, l, a));
        }
        p += bloco.len();
    }
}

/// Percorre os segmentos do JPEG até o EOI. `None` = estrutura inválida.
fn limpar_jpeg(b: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut saida = b[..2].to_vec();
    let (mut p, mut lado, mut pixels) = (2usize, None, false);
    loop {
        if *b.get(p)? != 0xFF {
            return None;
        }
        // FF repetido antes do marcador é preenchimento
        while *b.get(p + 1)? == 0xFF {
            p += 1;
        }
        let marcador = b[p + 1];
        if marcador == 0xD9 {
            saida.extend_from_slice(&[0xFF, 0xD9]);
            let (l, a) = lado?;
            return pixels.then_some((saida, l, a));
        }
        let tamanho = u16::from_be_bytes([*b.get(p + 2)?, *b.get(p + 3)?]) as usize;
        let segmento = b.get(p..p + 2 + tamanho).filter(|_| tamanho >= 2)?;
        if matches!(marcador, 0xC0..=0xCF) && !matches!(marcador, 0xC4 | 0xC8 | 0xCC) {
            let lados = segmento.get(5..9)?;
            lado = Some((u16::from_be_bytes([lados[2], lados[3]]) as u32, u16::from_be_bytes([lados[0], lados[1]]) as u32));
        }
        // fora: comentário e dados de aplicativo, menos os que mudam a cor (JFIF, ICC e Adobe)
        if marcador != 0xFE && !matches!(marcador, 0xE1 | 0xE3..=0xED | 0xEF) {
            saida.extend_from_slice(segmento);
        }
        p += segmento.len();
        if marcador == 0xDA {
            pixels = true;
            let inicio = p;
            // os pixels vão até o próximo marcador de verdade (FF00 e FFD0 a FFD7 fazem parte deles)
            while !(*b.get(p)? == 0xFF && !matches!(*b.get(p + 1)?, 0x00 | 0xD0..=0xD7)) {
                p += 1;
            }
            saida.extend_from_slice(&b[inicio..p]);
        }
    }
}

pub async fn obter(pool: &SqlitePool, escritorio_id: i64) -> Result<Marca, sqlx::Error> {
    let (nome_padrao, nome, largura, altura, versao): (String, Option<String>, Option<u32>, Option<u32>, Option<String>) = sqlx::query_as(
        "SELECT e.nome, m.nome, m.logo_largura, m.logo_altura, m.logo_versao
         FROM escritorios e LEFT JOIN marca_escritorio m ON m.escritorio_id = e.id WHERE e.id = ?",
    )
    .bind(escritorio_id)
    .fetch_one(pool)
    .await?;
    let logo = versao.zip(largura.zip(altura)).map(|(versao, (largura, altura))| LogoInfo { largura, altura, versao });
    Ok(Marca { nome: nome.unwrap_or_else(|| nome_padrao.clone()), nome_padrao, logo })
}

/// (bytes, tipo, versão) do logo guardado.
pub async fn logo(pool: &SqlitePool, escritorio_id: i64) -> Result<Option<(Vec<u8>, String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT logo, logo_tipo, logo_versao FROM marca_escritorio WHERE escritorio_id = ? AND logo IS NOT NULL").bind(escritorio_id).fetch_optional(pool).await
}

/// Nome vazio, ou igual ao do cadastro, volta ao padrão.
pub async fn salvar_nome(pool: &SqlitePool, escritorio_id: i64, nome: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO marca_escritorio (escritorio_id, nome) VALUES (?1, NULLIF(NULLIF(?2, ''), (SELECT nome FROM escritorios WHERE id = ?1)))
         ON CONFLICT (escritorio_id) DO UPDATE SET nome = excluded.nome",
    )
    .bind(escritorio_id)
    .bind(nome.trim())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn salvar_logo(pool: &SqlitePool, escritorio_id: i64, l: &Logo) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO marca_escritorio (escritorio_id, logo, logo_tipo, logo_largura, logo_altura, logo_versao) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (escritorio_id) DO UPDATE SET logo = excluded.logo, logo_tipo = excluded.logo_tipo,
             logo_largura = excluded.logo_largura, logo_altura = excluded.logo_altura, logo_versao = excluded.logo_versao",
    )
    .bind(escritorio_id)
    .bind(&l.bytes)
    .bind(l.tipo)
    .bind(l.largura)
    .bind(l.altura)
    .bind(&crate::util::sha256_hex(&l.bytes)[..16])
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn remover_logo(pool: &SqlitePool, escritorio_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE marca_escritorio SET logo = NULL, logo_tipo = NULL, logo_largura = NULL, logo_altura = NULL, logo_versao = NULL WHERE escritorio_id = ?")
        .bind(escritorio_id)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    fn bloco(tipo: &[u8], dados: &[u8]) -> Vec<u8> {
        [&(dados.len() as u32).to_be_bytes()[..], tipo, dados, &[0; 4]].concat()
    }

    /// PNG com a estrutura certa (os pixels não importam para a conferência).
    pub fn png(l: u32, a: u32) -> Vec<u8> {
        let ihdr = [&l.to_be_bytes()[..], &a.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
        [b"\x89PNG\r\n\x1a\n".to_vec(), bloco(b"IHDR", &ihdr), bloco(b"tEXt", b"Author\0Fulano"), bloco(b"IDAT", &[1, 2, 3]), bloco(b"IEND", &[])].concat()
    }

    fn jpeg(l: u16, a: u16) -> Vec<u8> {
        let seg = |m: u8, d: &[u8]| [&[0xFF, m][..], &(d.len() as u16 + 2).to_be_bytes(), d].concat();
        let sof = [&[8][..], &a.to_be_bytes(), &l.to_be_bytes(), &[1, 1, 0x11, 0]].concat();
        [vec![0xFF, 0xD8], seg(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"), seg(0xE1, b"Exif\0\0GPS"), seg(0xFE, b"oi"), seg(0xC2, &sof), seg(0xDA, &[1, 1, 0, 0, 63, 0]), vec![7, 0xFF, 0, 0xFF, 0xD0, 9], seg(0xDA, &[1, 1, 0, 0, 63, 0]), vec![5, 0xFF, 0xD9]].concat()
    }

    fn tem(b: &[u8], parte: &[u8]) -> bool {
        b.windows(parte.len()).any(|j| j == parte)
    }

    #[test]
    fn aceita_png_e_jpeg_e_tira_o_que_nao_e_imagem() {
        for (original, tipo, segredo) in [(png(300, 100), "image/png", &b"Fulano"[..]), (jpeg(300, 100), "image/jpeg", &b"GPS"[..])] {
            let l = conferir_logo(&[&original[..], b"<script>alert(1)</script>"].concat()).unwrap();
            assert_eq!((l.tipo, l.largura, l.altura), (tipo, 300, 100));
            assert!(tem(&original, segredo) && !tem(&l.bytes, segredo) && !tem(&l.bytes, b"<script>"));
            // o que ficou continua inteiro: conferir de novo dá o mesmo
            assert_eq!(conferir_logo(&l.bytes).unwrap(), l);
        }
    }

    #[test]
    fn recusa_outros_formatos_defeito_peso_e_dimensao() {
        for b in [&b""[..], b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>", b"GIF89a", b"RIFF0000WEBP", b"%PDF-1.7", b"PNG"] {
            assert_eq!(conferir_logo(b), Err(ErroLogo::Formato));
        }
        // cortado em qualquer ponto: erro, nunca pânico
        for inteiro in [png(300, 100), jpeg(300, 100)] {
            for n in 8..inteiro.len() {
                assert_eq!(conferir_logo(&inteiro[..n]), Err(ErroLogo::Defeito), "{n}");
            }
        }
        let mut enorme = png(300, 100);
        enorme[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(conferir_logo(&enorme), Err(ErroLogo::Defeito));
        assert_eq!(conferir_logo(&[png(300, 100), vec![0; MAX_BYTES]].concat()), Err(ErroLogo::Pesado));
        assert_eq!(conferir_logo(&png(2001, 100)), Err(ErroLogo::Dimensao(2001, 100)));
        assert_eq!(conferir_logo(&jpeg(300, 15)), Err(ErroLogo::Dimensao(300, 15)));
    }

    #[tokio::test]
    async fn nome_padrao_logo_e_exclusao_do_escritorio() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let id: i64 = sqlx::query_scalar("INSERT INTO escritorios (nome) VALUES ('Horizonte Ltda') RETURNING id").fetch_one(&pool).await.unwrap();
        assert_eq!(obter(&pool, id).await.unwrap(), Marca { nome: "Horizonte Ltda".into(), nome_padrao: "Horizonte Ltda".into(), logo: None });
        let l = conferir_logo(&png(300, 100)).unwrap();
        salvar_logo(&pool, id, &l).await.unwrap();
        salvar_nome(&pool, id, " Horizonte ").await.unwrap();
        let m = obter(&pool, id).await.unwrap();
        assert_eq!((m.nome.as_str(), m.logo.map(|x| (x.largura, x.altura))), ("Horizonte", Some((300, 100))));
        assert_eq!(logo(&pool, id).await.unwrap().unwrap().0, l.bytes);
        remover_logo(&pool, id).await.unwrap();
        assert_eq!(logo(&pool, id).await.unwrap(), None);
        assert_eq!(obter(&pool, id).await.unwrap().nome, "Horizonte");
        // vazio ou igual ao cadastro: volta a acompanhar o cadastro
        for padrao in ["", "Horizonte Ltda"] {
            salvar_nome(&pool, id, padrao).await.unwrap();
            assert_eq!(sqlx::query_scalar::<_, Option<String>>("SELECT nome FROM marca_escritorio WHERE escritorio_id = ?").bind(id).fetch_one(&pool).await.unwrap(), None);
        }
        // excluir o escritório leva a marca junto
        sqlx::query("DELETE FROM escritorios WHERE id = ?").bind(id).execute(&pool).await.unwrap();
        assert_eq!(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM marca_escritorio").fetch_one(&pool).await.unwrap(), 0);
    }
}
