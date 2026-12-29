//! Dados de demonstração determinísticos: 3 clientes com 12 meses de 2026,
//! gerados COMO ARQUIVOS (planilha CSV, extrato OFX, lote de XML de NF-e) e
//! ingeridos pelo pipeline real — a demo exercita a camada de dados de ponta
//! a ponta. Anomalias plantadas para o fechamento ter o que dizer:
//! pico de despesa em novembro, recebíveis vencidos, concentração de receita,
//! lançamentos sem categoria, movimentos sem lançamento, possível duplicidade
//! e NF de saída ≠ receita lançada em outubro (Comercial Verde).

use chrono::{Datelike, Duration, NaiveDate};
use sqlx::SqlitePool;

use crate::cofre::Cofre;
use crate::fontes::Entrada;
use crate::pipeline::{self, Cliente, ErroPipeline};
use crate::util::{iso, normalizar_texto};

mod carteira;

/// Data de corte da demo: o que vence depois disso está em aberto.
pub fn data_corte() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()
}

/// Gerador congruencial linear simples (determinístico, sem crate rand).
struct Lcg(u64);

impl Lcg {
    fn proximo(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn unif(&mut self) -> f64 {
        self.proximo() as f64 / (1u64 << 31) as f64
    }
    fn faixa(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unif()
    }
    fn inteiro(&mut self, a: u32, b: u32) -> u32 {
        a + self.proximo() % (b - a + 1)
    }
    fn pesado<'a, T>(&mut self, itens: &'a [(T, u32)]) -> &'a T {
        let total: u32 = itens.iter().map(|(_, p)| p).sum();
        let mut x = self.proximo() % total;
        for (t, p) in itens {
            if x < *p {
                return t;
            }
            x -= p;
        }
        &itens[0].0
    }
}

struct Comprador {
    nome: &'static str,
    cnpj: &'static str,
}

struct Despesa {
    categoria: &'static str,
    descricao: &'static str,
    fornecedor: &'static str,
    base: f64,
    dia: u32,
    /// multiplicador em novembro (pico plantado)
    pico_nov: f64,
}

struct Perfil {
    nome: &'static str,
    cnpj: &'static str,
    regime: &'static str,
    segmento: &'static str,
    /// CNAE principal (fictício para a empresa, real como classificação).
    cnae: &'static str,
    /// Simples: (anexo, atividade sujeita ao fator R)
    simples: Option<(&'static str, bool)>,
    /// Lucro Presumido: a atividade (chave do motor)
    presumido: Option<&'static str>,
    banco: (&'static str, &'static str, &'static str, &'static str), // (nome conta, bankid, agência, conta)
    categoria_receita: &'static str,
    descricao_venda: &'static str,
    compradores: Vec<(Comprador, u32)>,
    vendas_mes: (u32, u32),
    ticket: (f64, f64),
    prazo: (i64, i64),
    emite_nfe: bool,
    /// (categoria, descrição, percentual da receita, fornecedor)
    impostos: Vec<(&'static str, &'static str, f64, &'static str)>,
    /// (categoria, percentual da receita, fornecedores, compras por mês)
    cmv: Option<(&'static str, f64, Vec<&'static str>, u32)>,
    despesas: Vec<Despesa>,
    /// (comprador, competências) cujos títulos ficam em aberto
    inadimplente: (&'static str, Vec<u32>),
}

/// O que novembro traz para o escritório resolver.
struct Novembro {
    /// (dia, descrição, valor, contraparte): despesas pagas, sem categoria
    sem_categoria: Vec<(u32, &'static str, f64, &'static str)>,
    /// (dia, valor, histórico): movimentos do extrato sem lançamento
    extrato: Vec<(u32, f64, &'static str)>,
    /// o mesmo frete lançado duas vezes
    frete_duplicado: bool,
    /// nota de saída de outubro sem receita lançada
    nota_sem_receita: bool,
}

impl Novembro {
    fn padrao(p: &Perfil) -> Self {
        Novembro {
            sem_categoria: vec![
                (9, "PIX para Carlos Henrique", 1850.0, "Carlos Henrique"),
                (17, "Despesa diversa sem nota", 640.0, "Diversos"),
                (23, "Reembolso de despesas", 412.3, "Sócio"),
            ],
            extrato: vec![(21, 1250.0, "PIX RECEBIDO - REMETENTE NAO IDENTIFICADO"), (26, -2290.0, "PAGTO BOLETO DIVERSOS")],
            frete_duplicado: p.regime == "lucro_real",
            nota_sem_receita: p.emite_nfe && p.regime == "lucro_real",
        }
    }
}

fn d(nome: &'static str, desc: &'static str, forn: &'static str, base: f64, dia: u32, pico: f64) -> Despesa {
    Despesa { categoria: nome, descricao: desc, fornecedor: forn, base, dia, pico_nov: pico }
}

fn c(nome: &'static str, cnpj: &'static str, peso: u32) -> (Comprador, u32) {
    (Comprador { nome, cnpj }, peso)
}

fn perfis() -> Vec<Perfil> {
    vec![
        Perfil {
            nome: "Padaria Pão Dourado Ltda",
            cnpj: "12345678000190",
            cnae: "1091102",
            regime: "simples_nacional",
            segmento: "varejo",
            simples: Some(("I", false)),
            presumido: None,
            banco: ("Banco do Brasil", "001", "1234", "56789-0"),
            categoria_receita: "Vendas de mercadorias",
            descricao_venda: "Venda de pães e confeitaria",
            compradores: vec![
                c("Consumidor final (balcão)", "", 55),
                c("Mercado Bom Preço Ltda", "98765432000110", 15),
                c("Café da Esquina ME", "23456789000121", 12),
                c("Hotel Central Ltda", "34567890000132", 12),
                c("Restaurante Sabor & Arte", "45678901000143", 6),
            ],
            vendas_mes: (20, 26),
            ticket: (2400.0, 5200.0),
            prazo: (0, 3),
            emite_nfe: true,
            // perto da alíquota efetiva no Anexo I, sem separar a bebida (que já veio com ICMS-ST
            // e PIS/Cofins recolhidos): o caso do DAS pago a mais
            impostos: vec![("DAS - Simples Nacional", "DAS do mês", 0.086, "Receita Federal")],
            cmv: Some(("Compra de insumos", 0.30, vec!["Moinho Santa Clara", "Laticínios Serra Azul", "Distribuidora Doce Mel"], 4)),
            despesas: vec![
                d("Aluguel", "Aluguel da loja", "Imobiliária Lar Feliz", 6500.0, 5, 1.0),
                d("Salários", "Folha de pagamento", "Funcionários", 21000.0, 6, 1.0),
                d("Pró-labore", "Pró-labore dos sócios", "Sócios", 8000.0, 6, 1.0),
                d("Energia elétrica", "Conta de energia", "Enel", 3800.0, 15, 1.0),
                d("Água e esgoto", "Conta de água", "Sabesp", 900.0, 18, 1.0),
                d("Manutenção de equipamentos", "Manutenção de fornos", "TecFornos Assistência", 1500.0, 22, 5.0),
                d("Marketing", "Impulsionamento redes sociais", "Meta Ads", 1500.0, 10, 1.0),
                d("Software de gestão", "Sistema PDV", "PDV Fácil", 390.0, 8, 1.0),
                d("Honorários contábeis", "Honorários contábeis", "Escritório Contábil", 1200.0, 10, 1.0),
            ],
            inadimplente: ("Hotel Central Ltda", vec![11]),
        },
        Perfil {
            nome: "Studio Pixel Tecnologia Ltda",
            cnpj: "22333444000155",
            cnae: "6201501",
            regime: "lucro_presumido",
            segmento: "serviços de tecnologia",
            simples: None,
            presumido: Some("servicos"),
            banco: ("Itaú", "341", "0457", "22113-4"),
            categoria_receita: "Receita de serviços",
            descricao_venda: "Desenvolvimento de software - medição",
            compradores: vec![
                c("Agência Nova Onda Ltda", "56789012000154", 20),
                c("Rede Farma Mais S.A.", "67890123000165", 25),
                c("EducaTech Cursos Ltda", "78901234000176", 20),
                c("Construtora Alicerce Ltda", "89012345000187", 15),
                c("Clínica Vida Plena", "90123456000198", 10),
                c("Startup Logix", "01234567000109", 10),
            ],
            vendas_mes: (7, 9),
            ticket: (9000.0, 21000.0),
            prazo: (28, 32),
            emite_nfe: false,
            impostos: vec![
                ("ISS sobre serviços", "ISS do mês", 0.05, "Prefeitura Municipal"),
                ("PIS e COFINS", "PIS/COFINS do mês", 0.0365, "Receita Federal"),
                ("IRPJ e CSLL", "IRPJ/CSLL presumido", 0.0533, "Receita Federal"),
            ],
            cmv: Some(("Serviços de terceiros subcontratados", 0.10, vec!["Dev Freelancer João", "Code Studio Parceiros"], 2)),
            despesas: vec![
                d("Salários", "Folha de pagamento", "Funcionários", 45000.0, 6, 1.0),
                d("Pró-labore", "Pró-labore dos sócios", "Sócios", 15000.0, 6, 1.0),
                d("Aluguel", "Aluguel do escritório", "Coworking Hub", 7000.0, 5, 1.0),
                d("Software e cloud", "AWS, GitHub e licenças", "Amazon Web Services", 6500.0, 12, 1.0),
                d("Marketing digital", "Campanhas de mídia paga", "Google Ads", 3000.0, 14, 3.6),
                d("Internet e telefone", "Link dedicado", "Vivo Empresas", 600.0, 20, 1.0),
                d("Honorários contábeis", "Honorários contábeis", "Escritório Contábil", 1800.0, 10, 1.0),
            ],
            inadimplente: ("Agência Nova Onda Ltda", vec![8, 9, 10]),
        },
        Perfil {
            nome: "Comercial Verde Distribuidora Ltda",
            cnpj: "33444555000166",
            cnae: "4639701",
            regime: "lucro_real",
            segmento: "distribuição de alimentos",
            simples: None,
            presumido: None,
            banco: ("Bradesco", "237", "3321", "77810-2"),
            categoria_receita: "Vendas de mercadorias",
            descricao_venda: "Venda de mercadorias - pedido",
            compradores: vec![
                c("Rede SuperMais Supermercados", "11122233000144", 56),
                c("Mercadinho São Jorge", "22233344000155", 10),
                c("Atacadão Bairro Novo", "33344455000166", 14),
                c("Empório Natural Ltda", "44455566000177", 10),
                c("Hortifruti Boa Safra", "55566677000188", 10),
            ],
            vendas_mes: (22, 28),
            ticket: (9000.0, 24000.0),
            prazo: (25, 30),
            emite_nfe: true,
            impostos: vec![
                ("ICMS sobre vendas", "ICMS apurado", 0.07, "SEFAZ"),
                ("PIS e COFINS", "PIS/COFINS não cumulativo", 0.04, "Receita Federal"),
                ("IRPJ e CSLL", "IRPJ/CSLL estimativa mensal", 0.025, "Receita Federal"),
            ],
            cmv: Some(("Compra de mercadorias para revenda", 0.62, vec!["Cooperativa Agro Sul", "Indústria Grãos Bons", "Frigorífico Campo Belo"], 6)),
            despesas: vec![
                d("Fretes e logística", "Fretes de entrega", "TransRápido Logística", 9000.0, 25, 2.6),
                d("Salários", "Folha de pagamento", "Funcionários", 38000.0, 6, 1.0),
                d("Pró-labore", "Pró-labore dos sócios", "Sócios", 12000.0, 6, 1.0),
                d("Aluguel", "Aluguel do galpão", "Galpões Logísticos SA", 14000.0, 5, 1.0),
                d("Energia elétrica", "Energia do galpão", "CPFL", 4500.0, 16, 1.0),
                d("Combustível", "Combustível da frota", "Posto Rota 10", 6000.0, 28, 1.0),
                d("Software de gestão", "ERP", "Sistema ERP Cloud", 900.0, 8, 1.0),
                d("Honorários contábeis", "Honorários contábeis", "Escritório Contábil", 2500.0, 10, 1.0),
                d("Juros de empréstimo", "Juros capital de giro", "Banco Bradesco", 2200.0, 20, 1.0),
                d("Empréstimo - amortização", "Parcela capital de giro", "Banco Bradesco", 8000.0, 20, 1.0),
            ],
            inadimplente: ("Mercadinho São Jorge", vec![10, 11]),
        },
        // serviços de engenharia no Simples, Anexo V, folha baixa: o fator R fica
        // abaixo de 28% e a oportunidade de ir para o Anexo III aparece
        Perfil {
            nome: "Traço Fino Projetos de Engenharia Ltda",
            cnpj: "44555666000177",
            cnae: "7112000",
            regime: "simples_nacional",
            segmento: "projetos de engenharia",
            simples: Some(("V", true)),
            presumido: None,
            banco: ("Caixa", "104", "2210", "00451-7"),
            categoria_receita: "Receita de serviços",
            descricao_venda: "Projeto estrutural - medição",
            compradores: vec![
                c("Construtora Pedra Firme Ltda", "12121212000112", 30),
                c("Incorporadora Vista Alegre Ltda", "23232323000123", 25),
                c("Condomínio Jardim das Flores", "34343434000134", 15),
                c("Reforma Já Serviços Ltda", "45454545000145", 15),
                c("Arquitetura Linha Leve ME", "56565656000156", 15),
            ],
            vendas_mes: (5, 7),
            ticket: (9500.0, 16000.0),
            prazo: (20, 30),
            emite_nfe: false,
            impostos: vec![("DAS - Simples Nacional", "DAS do mês", 0.18, "Receita Federal")],
            cmv: Some(("Serviços de terceiros subcontratados", 0.08, vec!["Topografia Exata", "Sondagem Solo Firme"], 2)),
            despesas: vec![
                d("Salários", "Folha de pagamento", "Funcionários", 9500.0, 6, 1.0),
                d("Pró-labore", "Pró-labore dos sócios", "Sócios", 3500.0, 6, 1.0),
                d("Aluguel", "Aluguel da sala", "Edifício Centro Empresarial", 4200.0, 5, 1.0),
                d("Software de projeto", "Licenças de CAD e cálculo estrutural", "SoftEng Licenças", 2100.0, 12, 1.0),
                d("Veículos e deslocamento", "Combustível e pedágio das visitas", "Posto Estrada Real", 1600.0, 25, 1.0),
                d("Internet e telefone", "Internet e celulares", "Claro Empresas", 450.0, 20, 1.0),
                d("Honorários contábeis", "Honorários contábeis", "Escritório Contábil", 900.0, 10, 1.0),
            ],
            inadimplente: ("Reforma Já Serviços Ltda", vec![9, 10]),
        },
    ]
}

#[derive(Clone)]
struct Linha {
    competencia: NaiveDate,
    vencimento: NaiveDate,
    pagamento: Option<NaiveDate>,
    descricao: String,
    valor: f64,
    receita: bool,
    categoria: Option<String>,
    conta: Option<String>,
    contraparte: String,
    documento: String,
}

struct Nota {
    numero: u32,
    data: NaiveDate,
    valor: f64,
    comprador: usize,
}

struct ArquivosDemo {
    csv: String,
    ofx: String,
    /// O lote de notas e, na padaria, o cancelamento de uma delas em arquivo separado.
    nfe: Vec<(String, String)>,
}

/// Produtos da nota: (CFOP, NCM, CSOSN ou CST do ICMS, CST do PIS, percentual da nota).
/// As percentagens somam 100; o último item leva o que faltar de centavo.
type Produto = (&'static str, &'static str, &'static str, &'static str, i64);

/// Mistura de produtos por número da nota, para o mix mudar de uma venda para outra.
fn produtos(p: &Perfil, numero: u32) -> &'static [Produto] {
    // bebida fria: ICMS já recolhido por substituição (CSOSN 500) e PIS/Cofins pagos pela
    // indústria (monofásico, CST 04)
    const PADARIA: [&[Produto]; 4] = [
        &[("5102", "19059090", "102", "49", 74), ("5405", "22021000", "500", "04", 26)],
        &[("5102", "19052090", "102", "49", 81), ("5405", "22030000", "500", "04", 19)],
        &[("5102", "19059090", "102", "49", 63), ("5102", "04061010", "102", "49", 15), ("5405", "22011000", "500", "04", 22)],
        &[("5102", "19059090", "102", "49", 100)],
    ];
    const DISTRIBUIDORA: [&[Produto]; 2] = [
        &[("5102", "10063021", "000", "01", 60), ("5102", "15079011", "000", "01", 40)],
        &[("5102", "07133319", "000", "01", 100)],
    ];
    // medicamento e perfumaria: PIS/Cofins pagos pela indústria (monofásico), ICMS normal
    const FARMACIA: [&[Produto]; 2] = [
        &[("5102", "30049069", "102", "04", 70), ("5102", "21069030", "102", "49", 30)],
        &[("5102", "30049069", "102", "04", 62), ("5102", "33051000", "102", "04", 18), ("5102", "96190000", "102", "49", 20)],
    ];
    // ração: ICMS por substituição, PIS/Cofins normal
    const PET_SHOP: [&[Produto]; 2] = [
        &[("5405", "23091000", "500", "49", 58), ("5102", "42010090", "102", "49", 42)],
        &[("5102", "42010090", "102", "49", 100)],
    ];
    const VESTUARIO: [&[Produto]; 2] = [
        &[("5102", "62044200", "102", "49", 65), ("5102", "61091000", "102", "49", 35)],
        &[("5102", "62046200", "102", "49", 55), ("5102", "42022220", "102", "49", 45)],
    ];
    const METALURGICA: [&[Produto]; 2] = [
        &[("5101", "73089010", "000", "01", 70), ("5101", "73083000", "000", "01", 30)],
        &[("5101", "73089010", "000", "01", 100)],
    ];
    let lista: &'static [&'static [Produto]] = match p.segmento {
        "farmácia" => &FARMACIA,
        "pet shop" => &PET_SHOP,
        "vestuário" => &VESTUARIO,
        "indústria metalúrgica" => &METALURGICA,
        _ if p.regime == "simples_nacional" => &PADARIA,
        _ => &DISTRIBUIDORA,
    };
    lista[numero as usize % lista.len()]
}

fn br(v: f64) -> String {
    crate::util::formatar_reais(v).replace("R$ ", "")
}

fn dbr(d: NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

fn dia(ano: i32, mes: u32, dia: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(ano, mes, dia.min(28)).unwrap()
}

fn gerar(p: &Perfil, novembro: &Novembro, semente: u64) -> ArquivosDemo {
    let mut rng = Lcg(semente);
    let corte = data_corte();
    let conta = p.banco.0.to_string();
    let mut linhas: Vec<Linha> = Vec::new();
    let mut notas: Vec<Nota> = Vec::new();
    let mut num_nf = 1000u32;
    let mut extras_ofx: Vec<(NaiveDate, f64, &str)> = Vec::new();

    for mes in 1..=12u32 {
        let mut receita_mes = 0.0;
        let n = rng.inteiro(p.vendas_mes.0, p.vendas_mes.1);
        // sazonalidade leve: dezembro e julho mais fortes
        let saz = match mes {
            7 => 1.08,
            11 => 1.05,
            12 => 1.12,
            2 => 0.92,
            _ => 1.0,
        };
        for _ in 0..n {
            let comp = dia(2026, mes, rng.inteiro(1, 28));
            if comp > corte {
                continue;
            }
            let ci = {
                let pesos: Vec<(usize, u32)> = p.compradores.iter().enumerate().map(|(i, (_, w))| (i, *w)).collect();
                *rng.pesado(&pesos)
            };
            let comprador = &p.compradores[ci].0;
            let valor = (rng.faixa(p.ticket.0, p.ticket.1) * saz * 100.0).round() / 100.0;
            let venc = comp + Duration::days(rng.inteiro(p.prazo.0 as u32, p.prazo.1 as u32) as i64);
            let pag_prev = venc + Duration::days(rng.inteiro(0, 2) as i64);
            let inadimplente = comprador.nome == p.inadimplente.0 && p.inadimplente.1.contains(&mes);
            let pagamento = (!inadimplente && pag_prev <= corte).then_some(pag_prev);
            num_nf += 1;
            receita_mes += valor;
            linhas.push(Linha {
                competencia: comp,
                vencimento: venc,
                pagamento,
                descricao: format!("{} {}", p.descricao_venda, num_nf),
                valor,
                receita: true,
                categoria: Some(p.categoria_receita.into()),
                conta: Some(conta.clone()),
                contraparte: comprador.nome.into(),
                documento: if p.emite_nfe { format!("NF {num_nf}") } else { format!("RPS {num_nf}") },
            });
            if p.emite_nfe {
                notas.push(Nota { numero: num_nf, data: comp, valor, comprador: ci });
            }
        }
        // NF emitida sem lançamento de receita (Comercial Verde, outubro)
        if novembro.nota_sem_receita && mes == 10 {
            num_nf += 1;
            notas.push(Nota { numero: num_nf, data: dia(2026, 10, 27), valor: 18400.0, comprador: 0 });
        }
        let ultimo_dia = if mes == 12 { 15 } else { 28 };
        // custo das mercadorias / serviços
        if let Some((cat, pct, fornecedores, compras)) = &p.cmv {
            let total = receita_mes * pct;
            for k in 0..*compras {
                let comp = dia(2026, mes, rng.inteiro(1, ultimo_dia));
                let valor = (total / *compras as f64 * rng.faixa(0.85, 1.15) * 100.0).round() / 100.0;
                let venc = comp + Duration::days(rng.inteiro(10, 21) as i64);
                linhas.push(Linha {
                    competencia: comp,
                    vencimento: venc,
                    pagamento: (venc <= corte).then_some(venc),
                    descricao: format!("{cat} - lote {}", mes * 10 + k),
                    valor,
                    receita: false,
                    categoria: Some((*cat).into()),
                    conta: Some(conta.clone()),
                    contraparte: fornecedores[(k as usize) % fornecedores.len()].into(),
                    documento: format!("NF-ent {}", 50000 + mes * 100 + k),
                });
            }
        }
        // impostos sobre a receita do mês, vencem dia 20 do mês seguinte
        for (cat, desc, pct, orgao) in &p.impostos {
            let comp = dia(2026, mes, 28.min(ultimo_dia));
            let venc = if mes == 12 { dia(2027, 1, 20) } else { dia(2026, mes + 1, 20) };
            linhas.push(Linha {
                competencia: comp,
                vencimento: venc,
                pagamento: (venc <= corte).then_some(venc),
                descricao: format!("{desc} {:02}/2026", mes),
                valor: (receita_mes * pct * 100.0).round() / 100.0,
                receita: false,
                categoria: Some((*cat).into()),
                conta: Some(conta.clone()),
                contraparte: (*orgao).into(),
                documento: String::new(),
            });
        }
        // despesas fixas
        for desp in &p.despesas {
            if desp.dia > ultimo_dia {
                continue;
            }
            let comp = dia(2026, mes, desp.dia);
            let variacao = rng.faixa(0.95, 1.06);
            let pico = if mes == 11 { desp.pico_nov } else { 1.0 };
            let valor = (desp.base * variacao * pico * 100.0).round() / 100.0;
            linhas.push(Linha {
                competencia: comp,
                vencimento: comp,
                pagamento: (comp <= corte).then_some(comp),
                descricao: format!("{} {:02}/2026", desp.descricao, mes),
                valor,
                receita: false,
                categoria: Some(desp.categoria.into()),
                conta: Some(conta.clone()),
                contraparte: desp.fornecedor.into(),
                documento: String::new(),
            });
        }
        // tarifa bancária só no extrato (sem lançamento): movimento não conciliado
        if mes <= 11 {
            extras_ofx.push((dia(2026, mes, 28), -49.90, "TARIFA PACOTE DE SERVICOS"));
        }
    }

    // novembro: lançamentos sem categoria, sem conta, possível duplicidade e movimentos sem lançamento
    let nov = |dd| dia(2026, 11, dd);
    for &(dd, desc, valor, forn) in &novembro.sem_categoria {
        linhas.push(Linha {
            competencia: nov(dd),
            vencimento: nov(dd),
            pagamento: Some(nov(dd)),
            descricao: desc.into(),
            valor,
            receita: false,
            categoria: None,
            conta: if dd == 17 { None } else { Some(conta.clone()) },
            contraparte: forn.into(),
            documento: String::new(),
        });
    }
    if novembro.frete_duplicado {
        // mesma conta de frete lançada duas vezes
        let dup = Linha {
            competencia: nov(12),
            vencimento: nov(12),
            pagamento: Some(nov(12)),
            descricao: "Frete extra entrega região sul".into(),
            valor: 3480.0,
            receita: false,
            categoria: Some("Fretes e logística".into()),
            conta: Some(conta.clone()),
            contraparte: "TransRápido Logística".into(),
            documento: "CT-e 99812".into(),
        };
        linhas.push(dup.clone());
        linhas.push(dup);
    }
    for &(dd, valor, memo) in &novembro.extrato {
        extras_ofx.push((nov(dd), valor, memo));
    }

    // ---- planilha CSV ----
    let mut csv = String::from(
        "Data de competência;Vencimento;Data de pagamento;Descrição;Valor;Tipo;Categoria;Conta;Cliente/Fornecedor;Situação;Documento\n",
    );
    for l in &linhas {
        csv.push_str(&format!(
            "{};{};{};{};{};{};{};{};{};{};{}\n",
            dbr(l.competencia),
            dbr(l.vencimento),
            l.pagamento.map(dbr).unwrap_or_default(),
            l.descricao,
            br(l.valor),
            if l.receita { "Receita" } else { "Despesa" },
            l.categoria.clone().unwrap_or_default(),
            l.conta.clone().unwrap_or_default(),
            l.contraparte,
            if l.pagamento.is_some() { "Pago" } else { "Em aberto" },
            l.documento
        ));
    }

    // ---- extrato OFX: um movimento por título pago (data com folga de até 2 dias) ----
    let mut movs: Vec<(NaiveDate, f64, String)> = Vec::new();
    for l in &linhas {
        let Some(pag) = l.pagamento else { continue };
        let dt = (pag + Duration::days(rng.inteiro(0, 2) as i64)).min(corte);
        let memo = if l.receita {
            format!("PIX RECEBIDO {}", normalizar_texto(&l.contraparte).to_uppercase())
        } else {
            format!("PAGTO {}", normalizar_texto(&l.contraparte).to_uppercase())
        };
        movs.push((dt, if l.receita { l.valor } else { -l.valor }, memo));
    }
    for (dt, v, memo) in extras_ofx {
        movs.push((dt, v, memo.to_string()));
    }
    movs.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
    let (_, bankid, agencia, numero) = p.banco;
    let mut ofx = format!(
        "OFXHEADER:100\nDATA:OFXSGML\nVERSION:102\nSECURITY:NONE\nENCODING:USASCII\nCHARSET:1252\nCOMPRESSION:NONE\n\
         OLDFILEUID:NONE\nNEWFILEUID:NONE\n\n<OFX>\n<BANKMSGSRSV1>\n<STMTTRNRS>\n<STMTRS>\n<CURDEF>BRL\n<BANKACCTFROM>\n\
         <BANKID>{bankid}\n<BRANCHID>{agencia}\n<ACCTID>{numero}\n<ACCTTYPE>CHECKING\n</BANKACCTFROM>\n<BANKTRANLIST>\n\
         <DTSTART>20260101\n<DTEND>{}\n"
        ,
        corte.format("%Y%m%d")
    );
    for (i, (dt, v, memo)) in movs.iter().enumerate() {
        ofx.push_str(&format!(
            "<STMTTRN>\n<TRNTYPE>{}\n<DTPOSTED>{}\n<TRNAMT>{:.2}\n<FITID>{}{:05}\n<MEMO>{}\n</STMTTRN>\n",
            if *v < 0.0 { "DEBIT" } else { "CREDIT" },
            dt.format("%Y%m%d"),
            v,
            dt.format("%Y%m%d"),
            i,
            memo
        ));
    }
    ofx.push_str("</BANKTRANLIST>\n</STMTRS>\n</STMTTRNRS>\n</BANKMSGSRSV1>\n</OFX>\n");

    // ---- lote de NF-e ----
    let mut nfe = Vec::new();
    if p.emite_nfe {
        let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<loteNFe>\n");
        // a primeira nota de novembro da padaria para uma empresa foi cancelada, mas a venda
        // continua lançada: a conferência tem de achar
        let mut cancelada = None;
        for n in &notas {
            let comp = &p.compradores[n.comprador].0;
            let chave = format!(
                "35{:02}{:02}{}55001{:09}1{:08}0",
                n.data.year() % 100,
                n.data.month(),
                p.cnpj,
                n.numero,
                n.numero
            );
            if p.segmento == "varejo" && cancelada.is_none() && n.data >= nov(1) && !comp.cnpj.is_empty() {
                cancelada = Some(chave.clone());
            }
            let total = (n.valor * 100.0).round() as i64;
            let mut falta = total;
            let mut itens = String::new();
            let lista = produtos(p, n.numero);
            for (k, (cfop, ncm, icms, pis, pct)) in lista.iter().enumerate() {
                let v = if k + 1 == lista.len() { falta } else { total * pct / 100 };
                falta -= v;
                let v = v as f64 / 100.0;
                let grupo = if icms.len() == 3 && *icms != "000" { format!("<ICMSSN{icms}><orig>0</orig><CSOSN>{icms}</CSOSN></ICMSSN{icms}>") } else { "<ICMS00><orig>0</orig><CST>00</CST></ICMS00>".into() };
                itens.push_str(&format!(
                    "<det nItem=\"{}\"><prod><NCM>{ncm}</NCM><CFOP>{cfop}</CFOP><vProd>{v:.2}</vProd><indTot>1</indTot></prod>\
                     <imposto><ICMS>{grupo}</ICMS><PIS><PISOutr><CST>{pis}</CST></PISOutr></PIS></imposto></det>",
                    k + 1
                ));
            }
            let dest = if comp.cnpj.is_empty() {
                "<dest><xNome>CONSUMIDOR FINAL</xNome></dest>".to_string()
            } else {
                format!("<dest><CNPJ>{}</CNPJ><xNome>{}</xNome></dest>", comp.cnpj, comp.nome.replace('&', "&amp;"))
            };
            xml.push_str(&format!(
                "<nfeProc xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"4.00\"><NFe><infNFe Id=\"NFe{chave}\" versao=\"4.00\">\
                 <ide><mod>55</mod><serie>1</serie><nNF>{}</nNF><dhEmi>{}T10:00:00-03:00</dhEmi><tpNF>1</tpNF></ide>\
                 <emit><CNPJ>{}</CNPJ><xNome>{}</xNome></emit>{dest}{itens}\
                 <total><ICMSTot><vProd>{:.2}</vProd><vNF>{:.2}</vNF><vTotTrib>{:.2}</vTotTrib></ICMSTot></total></infNFe></NFe>\
                 <protNFe versao=\"4.00\"><infProt><chNFe>{chave}</chNFe><cStat>100</cStat></infProt></protNFe></nfeProc>\n",
                n.numero,
                iso(n.data),
                p.cnpj,
                p.nome,
                n.valor,
                n.valor,
                n.valor * 0.14
            ));
        }
        xml.push_str("</loteNFe>\n");
        nfe.push(("lote.xml".to_string(), xml));
        if let Some(ch) = cancelada {
            nfe.push((
                "cancelamento.xml".to_string(),
                format!(
                    "<procEventoNFe xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"1.00\"><evento><infEvento Id=\"ID110111{ch}01\"><chNFe>{ch}</chNFe>\
                     <tpEvento>110111</tpEvento><detEvento><descEvento>Cancelamento</descEvento></detEvento></infEvento></evento></procEventoNFe>\n"
                ),
            ));
        }
    }

    ArquivosDemo { csv, ofx, nfe }
}

/// Cria (ou reaproveita) os clientes de demonstração e ingere seus arquivos.
/// Idempotente: clientes são identificados pelo CNPJ e uma fonte que já teve
/// ingestão com sucesso não é reingerida.
pub async fn carregar_demo(pool: &SqlitePool, cofre: &Cofre) -> Result<Vec<Cliente>, ErroPipeline> {
    let itens = perfis().into_iter().map(|p| (Novembro::padrao(&p), p)).collect();
    let clientes = carregar(pool, cofre, itens, 0).await?;
    // saldo de abertura (01/01/2026) da conta com extrato: sem ele, o saldo bancário
    // seria só a soma do extrato do ano e duas empresas começariam no vermelho
    for (cnpj, abertura) in [("22333444000155", 116_000.0), ("33444555000166", 318_000.0)] {
        definir_abertura(pool, cnpj, abertura).await?;
    }
    // memória do escritório: a anotação que explica o pico de manutenção da padaria
    if let Some(padaria) = clientes.first() {
        sqlx::query(
            "INSERT OR IGNORE INTO anotacoes (cliente_id, competencia, conta, texto, nao_recorrente, autor)
             VALUES (?, '2026-11', 'Manutenção de equipamentos', 'Troca do compressor do forno. Não deve se repetir.', 1, 'Escritório (demonstração)')",
        )
        .bind(padaria.id)
        .execute(pool)
        .await?;
    }
    crate::benchmark::semear_referencia_demo(pool).await.map_err(ErroPipeline::from)?;
    Ok(clientes)
}

/// As 4 empresas de `carregar_demo` e mais 12: a carteira da demonstração pública.
pub async fn carregar_demo_ampliada(pool: &SqlitePool, cofre: &Cofre) -> Result<Vec<Cliente>, ErroPipeline> {
    let mut clientes = carregar_demo(pool, cofre).await?;
    let extras = carteira::extras();
    let aberturas: Vec<(&str, f64)> = extras.iter().map(|e| (e.perfil.cnpj, e.abertura)).collect();
    let itens = extras.into_iter().map(|e| (e.novembro, e.perfil)).collect();
    clientes.extend(carregar(pool, cofre, itens, perfis().len()).await?);
    for (cnpj, abertura) in aberturas {
        definir_abertura(pool, cnpj, abertura).await?;
    }
    Ok(clientes)
}

async fn definir_abertura(pool: &SqlitePool, cnpj: &str, abertura: f64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE contas_bancarias SET saldo_inicial = ?, data_saldo_inicial = '2026-01-01'
         WHERE id = (SELECT b.id FROM contas_bancarias b JOIN clientes c ON c.id = b.cliente_id
                     WHERE c.cnpj = ? ORDER BY (SELECT COUNT(*) FROM movimentos_bancarios m WHERE m.conta_bancaria_id = b.id) DESC, b.id LIMIT 1)
           AND saldo_inicial = 0",
    )
    .bind(abertura)
    .bind(cnpj)
    .execute(pool)
    .await?;
    Ok(())
}

async fn carregar(pool: &SqlitePool, cofre: &Cofre, itens: Vec<(Novembro, Perfil)>, primeiro: usize) -> Result<Vec<Cliente>, ErroPipeline> {
    let mut clientes = Vec::new();
    for (i, (novembro, p)) in itens.iter().enumerate() {
        let existente: Option<i64> = sqlx::query_scalar("SELECT id FROM clientes WHERE cnpj = ?")
            .bind(p.cnpj)
            .fetch_optional(pool)
            .await?;
        let cliente = match existente {
            Some(id) => pipeline::obter_cliente(pool, id).await?.expect("existe"),
            None => {
                let c = pipeline::criar_cliente(pool, p.nome, Some(p.cnpj), Some(p.regime), Some(p.segmento)).await?;
                if let Some((anexo, fator_r)) = p.simples {
                    // anexo configurado para o "DAS estimado" (e o fator R) já aparecerem na demo
                    sqlx::query("UPDATE clientes SET anexo_simples = ?, fator_r = ? WHERE id = ?")
                        .bind(anexo)
                        .bind(fator_r as i64)
                        .bind(c.id)
                        .execute(pool)
                        .await?;
                }
                c
            }
        };
        if let Some(a) = p.presumido {
            // só preenche o que falta: a escolha do escritório fica
            let partes = [crate::presumido::Parte { atividade: a.into(), parte_pontos: 10_000 }];
            sqlx::query("UPDATE clientes SET atividades_presumido = COALESCE(atividades_presumido, ?) WHERE id = ?")
                .bind(serde_json::to_string(&partes).expect("lista simples"))
                .bind(cliente.id)
                .execute(pool)
                .await?;
        }
        sqlx::query("UPDATE clientes SET cnae = COALESCE(cnae, ?) WHERE id = ?").bind(p.cnae).bind(cliente.id).execute(pool).await?;
        // toda empresa da demo tem salários: DCTFWeb e FGTS entram no calendário de obrigações
        sqlx::query("UPDATE clientes SET tem_folha = 1 WHERE id = ?").bind(cliente.id).execute(pool).await?;
        let arquivos = gerar(p, novembro, 20260 + (primeiro + i) as u64 * 7919);
        let slug = normalizar_texto(p.nome).replace(' ', "_");
        let um = |nome: String, texto: String| Entrada::Arquivo { nome, bytes: texto.into_bytes() };
        let mut entradas = vec![
            ("planilha", "Planilha financeira (demo)", um(format!("{slug}_lancamentos_2026.csv"), arquivos.csv)),
            ("ofx", "Extrato bancário (demo)", um(format!("{slug}_extrato_2026.ofx"), arquivos.ofx)),
        ];
        if !arquivos.nfe.is_empty() {
            let nfe = arquivos.nfe.into_iter().map(|(n, x)| (format!("{slug}_nfe_2026_{n}"), x.into_bytes())).collect();
            entradas.push(("nfe_xml", "NF-e emitidas (demo)", Entrada::Arquivos { arquivos: nfe }));
        }
        for (tipo, nome_fonte, entrada) in entradas {
            let fonte = pipeline::fonte_de_arquivo(pool, cofre, cliente.id, tipo, nome_fonte).await?;
            let ja: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ingestoes WHERE fonte_id = ? AND status = 'sucesso'")
                .bind(fonte.id)
                .fetch_one(pool)
                .await?;
            if ja == 0 {
                let ing = pipeline::ingerir(pool, cofre, fonte.id, entrada).await?;
                tracing::info!(cliente = %cliente.nome, tipo, status = %ing.status, novos = ing.brutos_novos, "demo ingerida");
            }
        }
        clientes.push(cliente);
    }
    Ok(clientes)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::metricas;

    #[tokio::test]
    async fn carteira_ampliada() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = Cofre::com_chave(&[3; 32]);
        let quatro = carregar_demo(&pool, &cofre).await.unwrap();
        let antes = metricas::fechamento(&pool, quatro[0].id, "2026-11").await.unwrap().resultado;
        let todos = carregar_demo_ampliada(&pool, &cofre).await.unwrap();
        assert_eq!(todos.len(), 16);
        let erros: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ingestoes WHERE status <> 'sucesso'").fetch_one(&pool).await.unwrap();
        assert_eq!(erros, 0);
        // as 4 primeiras não mudam
        assert_eq!(antes, metricas::fechamento(&pool, quatro[0].id, "2026-11").await.unwrap().resultado);
        for c in &todos[4..] {
            let m = metricas::fechamento(&pool, c.id, "2026-11").await.unwrap();
            assert!(m.receita > 30_000.0 && m.margem.abs() < 0.4, "{}: receita {} margem {}", c.nome, m.receita, m.margem);
        }
        // cada empresa vende o que é do ramo dela: remédio e ração têm tributo já recolhido, roupa não
        for (parte, tem) in [("Farmácia", true), ("Pet Shop", true), ("Boutique", false)] {
            let c = todos.iter().find(|c| c.nome.starts_with(parte)).unwrap();
            let h = crate::segregacao::historico_ate(&pool, c.id, "2026-11").await.unwrap();
            assert_eq!(h.is_some_and(|h| h.a_mais_centavos > 0), tem, "{parte}");
        }
    }

    #[tokio::test]
    async fn demo_ponta_a_ponta() {
        let (pool, _d) = crate::pipeline::testes::banco().await;
        let cofre = Cofre::com_chave(&[3; 32]);
        let clientes = carregar_demo(&pool, &cofre).await.unwrap();
        assert_eq!(clientes.len(), 4);
        let n_lanc: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos").fetch_one(&pool).await.unwrap();
        assert!(n_lanc > 500, "lançamentos: {n_lanc}");
        let erros: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ingestoes WHERE status <> 'sucesso'").fetch_one(&pool).await.unwrap();
        assert_eq!(erros, 0);

        // idempotente
        carregar_demo(&pool, &cofre).await.unwrap();
        let n2: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM lancamentos").fetch_one(&pool).await.unwrap();
        assert_eq!(n_lanc, n2);
        let n_cli: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM clientes").fetch_one(&pool).await.unwrap();
        assert_eq!(n_cli, 4);

        // padaria: novembro com pico de manutenção, vencidos e conciliação
        let padaria = &clientes[0];
        let m = metricas::fechamento(&pool, padaria.id, "2026-11").await.unwrap();
        assert!(m.receita > 50_000.0, "receita {}", m.receita);
        assert!(m.dre.iter().any(|l| l.grupo == "receita_bruta" && l.variacao_pct.is_some()));
        assert!(m.a_receber_vencido.qtd > 0);
        assert!(m.qualidade.sem_categoria >= 3);
        assert!(m.qualidade.movimentos_nao_conciliados >= 2);
        let manut = m.maiores_despesas.iter().find(|d| d.categoria.contains("Manutenção")).expect("pico de manutenção no top 5");
        assert!(manut.variacao_pct.unwrap() > 1.0);
        assert!(m.margem.abs() < 1.0, "margem é fração");
        // conciliação automática ligou a maior parte dos movimentos
        let (ligados, total): (i64, i64) = sqlx::query_as(
            "SELECT SUM(lancamento_id IS NOT NULL), COUNT(*) FROM movimentos_bancarios WHERE cliente_id = ?",
        )
        .bind(padaria.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(ligados as f64 / total as f64 > 0.9, "{ligados}/{total}");

        // comercial verde: concentração, duplicidade e NF ≠ receita em outubro
        let verde = &clientes[2];
        let nov = metricas::fechamento(&pool, verde.id, "2026-11").await.unwrap();
        assert!(nov.concentracao_receita[0].participacao > 0.4);
        assert!(nov.qualidade.duplicidades_suspeitas >= 1);
        let out = metricas::fechamento(&pool, verde.id, "2026-10").await.unwrap();
        assert!((out.notas_vs_receita.diferenca - 18400.0).abs() < 0.02, "{:?}", out.notas_vs_receita);
        assert!(nov.notas_vs_receita.diferenca.abs() < 0.02);

        // engenharia no Anexo V com folha baixa: o fator R vira oportunidade
        let eng = &clientes[3];
        let ops = crate::oportunidades::do_cliente(&pool, eng.id, None).await.unwrap();
        let f = ops.iter().find(|o| o.oportunidade.tipo == "fator_r").expect("fator R na engenharia");
        assert_eq!(f.oportunidade.natureza, "economia_anual");
        assert!(f.oportunidade.valor_centavos > 1_000_000, "{}", f.oportunidade.valor_centavos);

        // sem competência, o resumo usa o último mês fechado (não o mês corrente parcial)
        let r = metricas::resumo(&pool, verde.id, None).await.unwrap();
        let atual = crate::util::competencia_de(chrono::Local::now().date_naive());
        assert!(r.competencia < atual, "{}", r.competencia);
        let r = metricas::resumo(&pool, verde.id, Some("2026-12".into())).await.unwrap();
        assert_eq!(r.serie.len(), 12);
        // "não classificado" sai separado por tipo, nunca somando receita com despesa
        assert!(nov.dre.iter().all(|l| l.grupo != "nao_classificado"));
    }
}
