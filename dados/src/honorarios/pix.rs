//! Pix "copia e cola" estático (BR Code): o padrão EMV-QR de pagamento com o arranjo do Pix
//! (`br.gov.bcb.pix`), a chave do escritório, o valor e o identificador da cobrança. O QR code é
//! gerado aqui mesmo (crate `qrcode`, MIT/Apache). Não fala com banco nenhum: quem marca o
//! pagamento é o escritório.

use unicode_normalization::UnicodeNormalization;

/// CRC-16/CCITT-FALSE (polinômio 0x1021, início 0xFFFF), o do campo 63 do BR Code.
pub fn crc16(dados: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for b in dados {
        crc ^= (*b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// Campo EMV: ID de dois dígitos, tamanho de dois dígitos e o valor.
fn campo(id: &str, valor: &str) -> String {
    format!("{id}{:02}{valor}", valor.len())
}

/// Só letras e números sem acento, espaço e pontuação simples, no tamanho máximo do campo.
fn ascii(t: &str, max: usize) -> String {
    let s: String = t.nfd().filter(|c| c.is_ascii() && !c.is_ascii_control()).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// Confere e normaliza a chave Pix: CPF, CNPJ, e-mail, celular (+55...) ou chave aleatória.
pub fn validar_chave(chave: &str) -> Result<String, String> {
    let c = chave.trim();
    let digitos: String = c.chars().filter(char::is_ascii_digit).collect();
    let so_numero = c.chars().all(|x| x.is_ascii_digit() || ".-/() +".contains(x));
    let aleatoria = c.len() == 36 && c.chars().enumerate().all(|(i, x)| if [8, 13, 18, 23].contains(&i) { x == '-' } else { x.is_ascii_hexdigit() });
    if aleatoria {
        Ok(c.to_lowercase())
    } else if c.contains('@') {
        let e = c.to_lowercase();
        let ok = e.len() <= 77 && e.split_once('@').is_some_and(|(a, d)| !a.is_empty() && d.contains('.')) && !e.contains(char::is_whitespace);
        if ok { Ok(e) } else { Err("e-mail inválido para chave Pix".into()) }
    } else if c.starts_with('+') && so_numero {
        if digitos.starts_with("55") && (12..=13).contains(&digitos.len()) { Ok(format!("+{digitos}")) } else { Err("celular deve ser +55, DDD e número".into()) }
    } else if so_numero && (digitos.len() == 11 || digitos.len() == 14) {
        Ok(digitos)
    } else {
        Err("chave Pix inválida: use CPF, CNPJ, e-mail, celular com +55 ou a chave aleatória".into())
    }
}

/// O texto do Pix copia e cola. `txid` vai no campo 62 (até 25 letras e números).
pub fn payload(chave: &str, recebedor: &str, cidade: &str, valor_centavos: Option<i64>, txid: &str) -> Result<String, String> {
    let chave = validar_chave(chave)?;
    let conta = campo("00", "br.gov.bcb.pix") + &campo("01", &chave);
    if conta.len() > 99 {
        return Err("chave Pix longa demais".into());
    }
    let (nome, cidade) = (ascii(recebedor, 25), ascii(cidade, 15));
    if nome.is_empty() || cidade.is_empty() {
        return Err("informe o nome do recebedor e a cidade do Pix".into());
    }
    let txid: String = if !txid.is_empty() && txid.len() <= 25 && txid.chars().all(|c| c.is_ascii_alphanumeric()) { txid.into() } else { "***".into() };
    let mut p = campo("00", "01") + &campo("26", &conta) + &campo("52", "0000") + &campo("53", "986");
    if let Some(v) = valor_centavos.filter(|v| *v > 0) {
        p += &campo("54", &format!("{}.{:02}", v / 100, v % 100));
    }
    p += &(campo("58", "BR") + &campo("59", &nome) + &campo("60", &cidade) + &campo("62", &campo("05", &txid)) + "6304");
    let crc = crc16(p.as_bytes());
    Ok(format!("{p}{crc:04X}"))
}

/// O QR code do texto, em SVG (preto no branco, como o leitor do banco espera).
pub fn qr_svg(texto: &str) -> Result<String, String> {
    let codigo = qrcode::QrCode::with_error_correction_level(texto.as_bytes(), qrcode::EcLevel::M).map_err(|e| format!("QR code: {e}"))?;
    Ok(codigo.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).quiet_zone(true).build())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn crc_do_padrao_e_do_exemplo_do_manual_do_pix() {
        // valor de conferência do CRC-16/CCITT-FALSE
        assert_eq!(crc16(b"123456789"), 0x29B1);
        // exemplo do Manual de Padrões para Iniciação do Pix (Bacen), chave aleatória de exemplo
        let exemplo = "00020126580014br.gov.bcb.pix0136123e4567-e12b-12d1-a456-4266554400005204000053039865802BR5913Fulano de Tal6008BRASILIA62070503***63041D3D";
        assert_eq!(payload("123e4567-e12b-12d1-a456-426655440000", "Fulano de Tal", "BRASILIA", None, "").unwrap(), exemplo);
    }

    #[test]
    fn valor_txid_e_texto_sem_acento() {
        let p = payload("contato@escritorio-ficticio.com.br", "Escritório Exemplo Contábil Ltda", "São José dos Campos", Some(150_050), "LV12C202612").unwrap();
        assert!(p.contains("54071500.50"), "{p}");
        assert!(p.contains("5925Escritorio Exemplo Conta"), "nome cortado em 25: {p}");
        assert!(p.contains("6015Sao Jose dos Ca"), "cidade cortada em 15: {p}");
        assert!(p.contains("62150511LV12C202612"));
        let (corpo, crc) = p.split_at(p.len() - 4);
        assert_eq!(format!("{:04X}", crc16(corpo.as_bytes())), crc);
        assert!(qr_svg(&p).unwrap().starts_with("<?xml"));
    }

    #[test]
    fn chaves() {
        assert_eq!(validar_chave("123.456.789-09").unwrap(), "12345678909");
        assert_eq!(validar_chave("12.345.678/0001-95").unwrap(), "12345678000195");
        assert_eq!(validar_chave("+55 (11) 98765-4321").unwrap(), "+5511987654321");
        assert_eq!(validar_chave("Pix@Exemplo.com").unwrap(), "pix@exemplo.com");
        assert!(validar_chave("98765-4321").is_err());
        assert!(validar_chave("").is_err());
    }
}
