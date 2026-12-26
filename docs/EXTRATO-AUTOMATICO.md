# Extrato bancário automático (F4)

Pesquisa de 26/12/2026. **Como foi lida:** a rede desta sessão bloqueou a abertura dos sites (testados: Pluggy, Omie e
Banco Central). Tudo veio de **trechos devolvidos pela busca**, não da página inteira. Reler o original antes de assinar algo.

- **[P]** = trecho de página oficial de quem define o fato (norma, banco ou fornecedor falando do próprio produto e preço).
- **[B]** = blog, fórum, imprensa ou empresa falando de outra. **Não confirmado** = sem fonte primária.
- Data de cada afirmação: a consulta, 26/12/2026. Quando o trecho mostrou a data da página, ela está ao lado.

## Conclusão

1. **Não contratar agregador agora.** O MVP custa R$ 0: ler o extrato que o cliente já tem no Omie e manter o OFX, uma vez por
   semana, para os demais.
2. **O risco maior não é o preço, é uma regra de outubro.** A Resolução Conjunta nº 21, de 22/10/2026, exige que quem recebe dados
   por parceria tenha a capacidade atestada por **auditor registrado na CVM, ao menos uma vez por ano**, e proíbe a parceira de
   repassar os dados a terceiros [P: [texto consolidado, arts. 36 e 37](https://normativos.bcb.gov.br/Lists/Normativos/Attachments/51028/Res_Conj_0001_v10_L.pdf)].
   A Ledvia pode ser essa parceira. O preço da auditoria é desconhecido e pode passar o da API.
3. **Extrato automático já é comum.** Nibo, Domínio, Omie e Conta Azul têm. O que pode nos diferenciar é o que vem depois: o
   resultado do dia com a conta aberta, a projeção com erro medido e a decisão em R$.
4. **"Diário" quer dizer "até ontem".** O mercado entrega em D-1, às vezes D-2. A tela deve mostrar até que dia o dado vai.

## 1. Agregadores

| | Pluggy | Malvo | Belvo | TecnoSpeed |
|---|---|---|---|---|
| Conta PJ | Sim [P: [dados PJ](https://www.pluggy.ai/casos-de-uso/agregar-dados-pj)] | Sim, com CNPJ e CPF do representante [P: [docs](https://docs.malvo.io/sandbox/)]; testar com banco real | Sim, pede CPF e CNPJ [P: [docs](https://developers.belvo.com/products/aggregation_brazil/aggregation-brazil-integration-widget)] | Vende para ERP [P: [produto](https://tecnospeed.com.br/en/plugbank/open-finance-api/)]; PJ por banco não confirmado |
| Preço e mínimo | A partir de R$ 2.500/mês, até 500 conexões; excedente por requisição [P: [preços](https://www.pluggy.ai/en/pricing), [blog próprio](https://www.pluggy.ai/blog/api-de-banco-ou-agregador-open-finance)] | R$ 230/mês, que viram crédito e não acumulam; R$ 4 por consentimento até 1.000 [P: [site](https://malvo.io/)] | Sem valor público [P: [planos](https://belvo.com/plans-and-pricing/)]; relato de R$ 6 mil/mês [B: [fórum](https://www.tabnews.com.br/GuilhermeVieira/estou-desenvolvendo-um-app-de-financas-pessoais-e-nao-consigo-pagar-o-open-finance-pluggy-r2-5k-mes-belvo-r6k-mes-tecnospeed-r1-5k-de-entrada-r540)] | Sem valor público; relato de R$ 1.500 de entrada + R$ 540/mês [B: mesmo fórum] |
| Teste | 15 dias, sem cartão [P: preços] | Sandbox grátis, dados simulados [P: docs]; teste com banco real não confirmado | Sandbox grátis; produção é paga [P: planos] | Sandbox [P: produto] |
| Atualização | Diária e com aviso [P: [conciliação](https://www.pluggy.ai/casos-de-uso/conciliacao-bancaria)]; movimento novo leva até 24 h [P: [limites](https://docs.pluggy.ai/en/docs/open-finance/rate-limits)] | Até 4 leituras/dia e 240/mês por conta [P: [limites](https://docs.malvo.io/reference/openfinance-limits/)] | Sugere saldo diário e transação **semanal**, com aviso de novas [P: [limites](https://developers.belvo.com/products/aggregation_brazil/aggregation-brazil-data-retrieval-limits)] | Não confirmado |
| Consentimento | Sem prazo por padrão; Inter PJ, 1 ano [P: [docs](https://docs.pluggy.ai/pt/docs/connections/consents)] | Não confirmado | 3, 6, 9, 12 meses ou sem prazo [P: [portal](https://developers.belvo.com/products/aggregation_brazil/aggregation-brazil-mybelvoportal)] | Não confirmado |
| Bancos | Itaú, Bradesco, Santander, Sicredi, Sicoob, C6; Cora por conexão direta [P: [cobertura](https://docs.pluggy.ai/en/docs/open-finance/institutions-coverage)] | Lista não confirmada | Lista não conferida | "Mais de 47" [P: produto] |
| Quem recebe do banco | Instituição do próprio grupo, autorizada como iniciadora de pagamento [P: [site](https://www.pluggy.ai/produtos/open-finance)] | **Celcoin**; a Malvo não é participante direta [P: [blog próprio](https://malvo.io/blog/instituicao-de-pagamento-o-que-e-regras-bc)] | Não conferido | Não conferido |

**Quem assina.** São dois atos. A **Ledvia** contrata o agregador. O **representante da empresa cliente** autoriza no banco; em
conta PJ pode faltar a [aprovação de um segundo assinante](https://docs.pluggy.ai/en/docs/connections/resources) [P]. O contador não
autoriza pelo cliente: só o titular pode [P: [Pluggy](https://docs.pluggy.ai/en/docs/security/data-protection)]. A autorização cita cada
parceira pelo nome [B: [Pluggy sobre a norma](https://www.pluggy.ai/blog/resolucao-conjunta-21-open-finance)].

**LGPD.** O que copiarmos para o nosso banco fica sob nossa proteção [P: Pluggy, mesma página]. O agregador precisa entrar como
suboperador em `docs/lgpd/dpa.md`. Cláusulas de operador e contrato padrão dos agregadores: não confirmado.

**Dúvidas para o advogado, antes de contratar:**
- A Ledvia é "entidade parceira"? Então quem paga a auditoria? O Banco Central ainda vai definir a documentação exigida [P: texto consolidado].
- Mostrar o extrato ao escritório de contabilidade é "repassar a terceiros"?
- Na Malvo a cadeia é Celcoin → Malvo → Ledvia. Com a proibição de repasse, ela é permitida? **Por isso o preço baixo não basta para escolhê-la.**

## 2. APIs próprias dos bancos

| Banco | Extrato PJ | Custo | Acesso e uso por terceiro |
|---|---|---|---|
| Inter | Sim, até 90 dias por consulta, 10 chamadas/min [P: [docs](https://developers.bancointer.com.br/reference/extrato-1)] | Não confirmado | Certificado de 1 ano. **MEI não tem acesso** [P: [ajuda](https://ajuda.inter.co/conta-digital-pessoa-juridica/o-inter-disponibiliza-alguma-api-para-minha-conta-digital-pj); página antiga, reconferir]. O cliente cria a integração; ERPs já [usam assim](https://ajuda.omie.com.br/pt-BR/articles/11386318-configurando-a-integracao-com-o-banco-inter-extrato-via-api) [B] |
| Banco do Brasil | Sim, com lançamentos do próprio dia [P: [API](https://bb.com.br/site/developers/api-extratos/)] | Portal grátis; tarifa da API não confirmada | Termo, cadastro e certificado [P: [apoio](https://apoio.developers.bb.com.br/apis/80?topico=19587364&versaoApi=2)]. Só contas do CNPJ dono da aplicação: uma por cliente |
| Sicoob | Sim, saldo e extrato [P: [portal](https://www.sicoob.com.br/web/sicoob/servicos-empresa/-/asset_publisher/lPNqdz0jZZX1/content/id/166036588)] | **Sem custo para cooperado** [P: mesma] | Certificado A1 do cooperado **ou empresa parceira cadastrada** [P: [parceiras](https://developers.sicoob.com.br/portal/empresas-parceiras)]; IP fixo cadastrado |
| Itaú | "Conciliação de Conta Corrente PJ" [P: [página](https://www.itau.com.br/empresas/pagamentos-recebimentos/gestao-financeira)] | Não confirmado | Pelo gerente da conta [P: [portal](https://devportal.itau.com.br/nossas-apis/openfinance), página de cerca de 4 anos] |
| Santander | Sim, inclusive de outros bancos ligados por Open Finance [P: [API](https://developer.santander.com.br/api/overview/balance-and-statement)] | Não confirmado | Adesão no portal; certificado é do cliente. Terceiro não confirmado |
| Bradesco | "Saldo e extrato", segundo o Omie [B: [ajuda](https://ajuda.omie.com.br/pt-BR/articles/17604832-mudanca-na-integracao-automatica-bradesco)] | Não confirmado | Credenciais do banco, por cliente |
| Cora | Sim [P: [integração direta](https://www.cora.com.br/blog/integracao-direta-cora/)] | Cora Pro, R$ 44,90/mês, na integração direta [P: mesma] | Para atender clientes de outra empresa existe a modalidade Parceria |
| Asaas | Sim [P: [docs](https://docs.asaas.com/reference/recuperar-extrato)] | Não confirmado | Sandbox; uso por terceiro não confirmado |
| Sicredi, C6 | API de extrato **não encontrada**: vimos só [Pix](https://www.sicredi.com.br/media/produtos/filer_public/2026/01/13/guia_tecnico_integracoes_apipix.pdf) e [boleto e e-commerce](https://www.c6bank.com.br/blog/api-c6-bank) | – | Usar OFX ou agregador |

**Leitura:** é uma integração, um cadastro e um certificado por banco. Não escala. Só vale se vários clientes do piloto usarem o
mesmo banco (Sicoob e Inter são os mais abertos).

## 3. ERPs que já lemos

| ERP | O que a API entrega além dos títulos | Falta |
|---|---|---|
| **Omie** | Serviço "Extrato de Conta Corrente" [P: [lista](https://developer.omie.com.br/service-list/)] e saldo [P: [ajuda](https://ajuda.omie.com.br/pt-BR/articles/14653799-listando-o-extrato-bancario-via-api)]. O Omie recebe o banco em D-1 por Open Finance [P: [ajuda](https://ajuda.omie.com.br/pt-BR/articles/15459744-configurando-o-open-finance)] | É o extrato **do ERP** e inclui previsões. Parâmetros e campos: não confirmados |
| **Conta Azul** | [Saldo atual](https://developers.contaazul.com/docs/financial-apis-openapi/v1/searchbalancebyfinancialaccountid), transferências, baixas e nº de linhas do banco ainda não conciliadas [P: [mudanças](https://developers.contaazul.com/changelog)] | **Extrato não encontrado** na API. O banco entra lá em D-1 por API ou até 48 h por Open Finance [P: [ajuda](https://ajuda.contaazul.com/hc/pt-br/articles/22052814567565-Open-Finance-como-funciona-a-integra%C3%A7%C3%A3o-na-Conta-Azul)] |
| **Bling** | Lançamentos de "Caixas e Bancos", com filtro de data e de conciliação [P: [mudanças](https://developer.bling.com.br/changelogs)] | Saldo não confirmado. A ajuda só mostra banco por [OFX](https://ajuda.bling.com.br/hc/pt-br/articles/360051642334-Como-fazer-a-Concilia%C3%A7%C3%A3o-Banc%C3%A1ria-das-minhas-contas) |

## 4. Notas direto da Receita

| | NF-e (NFeDistribuicaoDFe) | NFS-e nacional (ADN) |
|---|---|---|
| Certificado | Digital do CNPJ interessado | Digital com a mesma raiz de CNPJ [P: [manual, 03/11/2026](https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual/manual-contribuintes-api-adn-snnfse-v1-1-20261103.pdf)] |
| Custo | Tarifa do serviço: não encontrada. Há o custo do certificado | Idem |
| Limites | Só os últimos 3 meses; 20 consultas/h por chave; sem nota nova, esperar 1 h; excesso bloqueia por 1 h [B: [Focus](https://focusnfe.com.br/blog/nota-tecnica-2014-002/), [nfe.io](https://nfe.io/docs/distribuicao-processamento-e-periodicidade/)] | Consulta em sequência; esperar 1 h quando acaba [P: manual dos [municípios](https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual/manual-municipios-apis-adn-sistema-nacional-nfs-e-v1-2-out21025.pdf)] |
| Cobre | **Compras**. Nota completa só depois da manifestação; antes, resumo [B: [TecnoSpeed](https://blog.tecnospeed.com.br/nota-tecnica-2014-002-versao-1-10-da-nf-e-distribuicao-do-evento-de-comprovante-de-entrega/)] | Serviços **prestados e tomados** [P: [manual](https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual/manual-contribuintes-apis-adn-sistema-nacional-nfse.pdf)] |
| **Não cobre** | **As vendas do próprio emitente** [B: mesma] e **NFC-e, a venda do varejo** [B: [artigo](https://fiscalapi.com.br/blog/xml-nfce-modelo-65-chave-de-acesso/)] | Nota de município que não envia ao sistema nacional |

NFC-e depende de cada estado: SP publica [serviço próprio](https://portal.fazenda.sp.gov.br/servicos/nfce/Paginas/sae-nfce.aspx) [P], mas há relato de
que só funcionava em teste em fev/2026 [B]. **Nota não é dinheiro na conta:** completa o extrato, não substitui. Para o varejo, a venda
do dia vem do extrato (Pix e cartão já com desconto de taxa e prazo) ou do caixa da loja, não da Receita.

## 5. O que o contador já encontra no mercado

| Produto | Banco automático | Visão que oferece |
|---|---|---|
| Nibo | Toda manhã, com o dia anterior [P: [ajuda](https://ajuda.nibo.com.br/pt-BR/articles/10206238-entenda-como-funciona-a-conexao-de-contas)]; convite por link ao cliente [P: [ajuda](https://ajuda.nibo.com.br/pt-BR/articles/17066607-mais-flexibilidade-para-solicitar-a-conexao-de-contas-no-conciliador-open-finance)] | Fluxo projetado e relatórios gerenciais |
| Domínio | D+1, 14 instituições, consentimento sem prazo [P: [suporte](https://suporte.dominioatendimento.com/central/faces/solucao.html?codigo=11706)] | Conciliação e lançamento contábil |
| Omie | D-1 [P: ajuda acima] | Orienta caixa diário, projeção semanal e DRE mensal [B: [blog](https://www.omie.com.br/blog/dashboard-financeiro-indicadores-e-como-montar/)] |
| Conta Azul | D-1 a D-2 [P: ajuda acima] | Painel da carteira e fluxo de caixa diário [P: [BPO](https://contaazul.com/bpo-financeiro/)] |
| Jota, 100 Contas | Open Finance | DRE automática [P: [Jota](https://jota.ai/blog/arquivo/relatorio-financeiro-automatico-2026/), [100 Contas](https://100contas.com/)] |
| Visio.ai | Open Finance, D-1 | Já escreve sobre **DRE diária** para franquias [P: [artigo](https://visio.ai/pt/r/socio-quer-dre-diaria-viavel-rede-franquia-multi-loja)] |

- **Comum:** extrato D-1, conciliação, caixa diário, DRE por mês.
- **Não encontramos** nos quatro primeiros: resultado por dia ou semana com projeção do mês. Busca curta, **não prova que não exista**.
- **Nossa aposta:** resultado diário por competência, "Ver a conta" em cada número, erro medido da projeção e carteira ordenada por R$ em
  risco, sem trocar o ERP. Não vender "extrato automático" como novidade.

## Custo por mês

Premissas: 1 consentimento = 1 empresa em 1 banco; **2 bancos por cliente** (chute, medir no piloto); preços publicados acima; sem imposto,
auditoria, advogado, suporte ou desenvolvimento. Na Pluggy, sem requisição excedente e contando 1 conexão por consentimento.

| | 10 clientes (20) | 50 clientes (100) | 200 clientes (400) |
|---|---|---|---|
| ERP + OFX | R$ 0 | R$ 0 | R$ 0 |
| Malvo: maior entre R$ 230 e nº × R$ 4 | R$ 230 (R$ 23 por cliente) | R$ 400 (R$ 8) | R$ 1.600 (R$ 8) |
| Pluggy: mínimo, até 500 conexões | R$ 2.500 (R$ 250) | R$ 2.500 (R$ 50) | R$ 2.500 (R$ 12,50) |
| TecnoSpeed (relato de fórum) | R$ 540 + R$ 1.500 de entrada | não dá para estimar | não dá para estimar |
| Belvo | sem preço | sem preço | sem preço |

- A Pluggy empata com a Malvo em 625 consentimentos (2.500 ÷ 4), já acima das 500 conexões do preço publicado.
- Com 3 bancos por cliente, 200 clientes dão 600: Malvo R$ 2.400; Pluggy só com proposta.
- **A auditoria anual pode mudar tudo:** cada R$ 12.000 por ano somam R$ 1.000 por mês, ou R$ 100 por cliente com 10 clientes
  (valor ilustrativo, não é cotação).

## Recomendação: a menor versão

**Agora (R$ 0):** (a) trazer do Omie os lançamentos de conta corrente; (b) usar o saldo do Conta Azul só para conferir; (c) para os outros,
OFX uma vez por semana, com lembrete. Isso já testa se o contador quer olhar o resultado no meio do mês.

**Pronto quando:** em 3 clientes reais, por 4 semanas, o saldo da Ledvia bate ao centavo com o do banco e o contador abre a visão
semanal sem ser chamado.

**Contratar agregador só com os três:** resposta do advogado, 10 clientes que peçam o dado diário, e preço cobrado que cubra o custo.
Pela cadeia mais curta, começar a conversa pela Pluggy. Malvo só se a dúvida do repasse for resolvida por escrito.

## Integração no modelo de fontes atual

1. **Omie (feito, falta validar com conta real, E1):** `omie.rs` lê o extrato de conta corrente do ERP e descarta as previsões. Não é prova do
   banco: conciliar o ERP com ele mesmo sempre "bate". Por isso entra com `origem = 'erp'`, fora da conciliação, do caixa e da DRE.
2. **Agregador (depois):** `fontes/agregador.rs` com `Extrator` e `normalizar`, registrado em `catalogo()`, `criar_extrator()` e
   `normalizar()`. Sai em `ContaBancaria` e `Movimento`, como o OFX. Conciliação e caixa já leem esses registros.
3. **Credencial:** a chave do agregador é da Ledvia e fica no servidor. Na fonte do cliente fica só o código da conexão.
4. **Agenda:** usar `diaria`, que já existe. A `horaria` faria cerca de 720 leituras por mês e passaria do limite de 240.
5. **Duplicidade:** o mesmo movimento por OFX e por agregador tem códigos diferentes e entraria duas vezes. Definir **uma fonte por conta e
   período** antes de ligar.
6. **Saúde da fonte:** consentimento vencido devolve **lista vazia**, não erro [P: Pluggy, consentimentos]. Tratar como "reconectar", nunca como
   "sem movimento".

## Depende do fundador

- Perguntar a cada escritório do piloto: quais ERPs, quais bancos, quantas contas por cliente, quantos MEI.
- Conseguir uma conta Omie de teste ou de cliente que aceite (E1).
- Levar as três dúvidas da norma a um advogado.
- Se quiser testar: criar a conta na Pluggy (15 dias grátis) e pedir por escrito preço do excedente, contrato e exigência de auditoria.
- Decidir se o dado diário entra no preço ou é cobrado à parte.
