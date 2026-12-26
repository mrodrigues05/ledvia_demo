// Leitura das notas da calculadora (site/decisao-de-marco/notas.js), caso a caso, com as
// estruturas encontradas em XML reais publicados (NF-e, NFS-e nacional, ABRASF 1.0 e 2.x
// de vários provedores, São Paulo, IPM, Nota Carioca por SOAP, CT-e, pedidos sem nota).
// Os dados são fictícios: CNPJ e CPF com dígito verificador errado de propósito.
// Uso: node scripts/site/testar-leitura.mjs
import { documento, lerCSV, lerXML, lerLote, montarEmpresas, operacao } from "../../site/decisao-de-marco/notas.js";

let falhas = 0, casos = 0;
function conferir(ok, msg) {
  casos++;
  if (!ok) {
    falhas++;
    console.log("FALHA", msg);
  }
}
const igual = (a, b, msg) => conferir(JSON.stringify(a) === JSON.stringify(b), `${msg}: ${JSON.stringify(a)} ≠ ${JSON.stringify(b)}`);

// documento com o dígito verificador errado: não existe
function dvErrado(base, pesos) {
  let num = base;
  for (const p of pesos) {
    const s = [...num].reduce((t, d, i) => t + Number(d) * p[i], 0) % 11;
    num += String(((s < 2 ? 0 : 11 - s) + 1) % 10);
  }
  return num;
}
const cnpj = (b) => dvErrado(b, [[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2], [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]]);
const cpf = (b) => dvErrado(b, [[10, 9, 8, 7, 6, 5, 4, 3, 2], [11, 10, 9, 8, 7, 6, 5, 4, 3, 2]]);
const P = cnpj("900000010001"), T = cnpj("900000020001"), P2 = cnpj("900000030001");
const PF = cpf("900000001");
const chave = (n) => "3550308" + "2" + P + "0" + String(n).padStart(13, "0") + "26" + "1100000001".slice(0, 50 - 37);
const K1 = chave(1).padEnd(50, "0"), K2 = chave(2).padEnd(50, "0"), K3 = chave(3).padEnd(50, "0"), K4 = chave(4).padEnd(50, "0");

const abrasf2 = ({ numero = 70, prestadorNaDeclaracao = true, extraInf = "", extraComp = "", valores = "<ValorServicos>40000</ValorServicos><DescontoIncondicionado>0</DescontoIncondicionado>" } = {}) => `
<CompNfse xmlns="http://www.giss.com.br/tipos-v2_04.xsd"><Nfse versao="2.00"><InfNfse Id="1"><Numero>${numero}</Numero>
<DataEmissao>2026-02-11T10:46:50-03:00</DataEmissao>${extraInf}<ValoresNfse><BaseCalculo>40000</BaseCalculo></ValoresNfse>
<PrestadorServico><RazaoSocial>CONSULTORIA FICTICIA LTDA</RazaoSocial>${prestadorNaDeclaracao ? "" : `<IdentificacaoPrestador><CpfCnpj><Cnpj>${P}</Cnpj></CpfCnpj></IdentificacaoPrestador>`}</PrestadorServico>
<DeclaracaoPrestacaoServico><InfDeclaracaoPrestacaoServico><Rps><IdentificacaoRps><Numero>5</Numero></IdentificacaoRps><DataEmissao>2026-01-30</DataEmissao></Rps>
<Competencia>2026-02-11</Competencia><Servico><Valores>${valores}</Valores></Servico>
${prestadorNaDeclaracao ? `<Prestador><CpfCnpj><Cnpj>${P}</Cnpj></CpfCnpj></Prestador>` : ""}
<Tomador><IdentificacaoTomador><CpfCnpj><Cnpj>${T}</Cnpj></CpfCnpj></IdentificacaoTomador><RazaoSocial>CLIENTE FICTICIO SA</RazaoSocial></Tomador>
</InfDeclaracaoPrestacaoServico></DeclaracaoPrestacaoServico></InfNfse></Nfse>${extraComp}</CompNfse>`;

const nacional = ({ k, valor = "1000.00", extraDps = "", desconto = "" }) => `<NFSe xmlns="http://www.sped.fazenda.gov.br/nfse" versao="1.01"><infNFSe Id="NFS${k}">
<nNFSe>1</nNFSe><dhProc>2026-03-02T10:00:00-03:00</dhProc><emit><CNPJ>${P}</CNPJ><xNome>SERVICOS FICTICIOS LTDA</xNome></emit>
<DPS versao="1.01"><infDPS Id="DPS1"><tpAmb>1</tpAmb><dhEmi>2026-03-02T09:00:00-03:00</dhEmi>${extraDps}<prest><CNPJ>${P}</CNPJ></prest>
<toma><CNPJ>${T}</CNPJ><xNome>CLIENTE FICTICIO SA</xNome></toma><valores><vServPrest><vServ>${valor}</vServ></vServPrest>${desconto}</valores></infDPS></DPS></infNFSe></NFSe>`;

// 1. ABRASF 2.04 (GISS): o CNPJ do prestador só na declaração
{
  const r = lerXML(abrasf2());
  igual(r.notas.length, 1, "giss: 1 nota");
  const n = r.notas[0];
  igual([n.emit.doc, n.emit.nome, n.dest.doc, n.valor, n.data, n.chave], [P, "CONSULTORIA FICTICIA LTDA", T, 40000, "2026-02-11", `nfse:${P}:70`], "giss: prestador da declaração, data da nota (não a do RPS)");
}
// 2. ABRASF 2 de Goiânia: declaração sem InfDeclaracao, Prestador/IdentificacaoPrestador
{
  const x = `<ConsultarNfseRpsResposta><CompNfse><Nfse><InfNfse><Numero>370</Numero><DataEmissao>2011-08-30T00:00:00</DataEmissao>
<DeclaracaoPrestacaoServico><IdentificacaoRps><Numero>14</Numero></IdentificacaoRps><Servico><Valores><ValorServicos>1000.00</ValorServicos><DescontoIncondicionado>0.00</DescontoIncondicionado></Valores></Servico>
<Prestador><IdentificacaoPrestador><CpfCnpj><Cnpj>${P}</Cnpj></CpfCnpj></IdentificacaoPrestador></Prestador>
<Tomador><IdentificacaoTomador><CpfCnpj><Cpf>${PF}</Cpf></CpfCnpj></IdentificacaoTomador></Tomador></DeclaracaoPrestacaoServico></InfNfse></Nfse></CompNfse></ConsultarNfseRpsResposta>`;
  const n = lerXML(x).notas[0];
  igual([n.emit.doc, n.dest.doc, n.valor, n.chave], [P, PF, 1000, `nfse:${P}:370`], "goiânia");
}
// 3. Thema: <Cpf> preenchido e <Cnpj> vazio
{
  const x = `<CompNfse><Nfse><InfNfse><Numero>2</Numero><DataEmissao>2016-08-12</DataEmissao><Servico><Valores><ValorServicos>10.00</ValorServicos></Valores></Servico>
<PrestadorServico><IdentificacaoPrestador><Cnpj>${P}</Cnpj></IdentificacaoPrestador><RazaoSocial>EMITENTE FICTICIO</RazaoSocial></PrestadorServico>
<TomadorServico><IdentificacaoTomador><CpfCnpj><Cpf>${PF}</Cpf><Cnpj></Cnpj></CpfCnpj></IdentificacaoTomador><RazaoSocial>PESSOA FICTICIA</RazaoSocial></TomadorServico></InfNfse></Nfse></CompNfse>`;
  igual(lerXML(x).notas[0].dest.doc, PF, "thema: o documento preenchido, não a tag vazia");
}
// 4. Betha: SOAP com ComplNfse, duas notas, uma cancelada
{
  const um = (n, canc) => `<ComplNfse><Nfse><InfNfse><Numero>${n}</Numero><DataEmissao>2013-12-17T21:39:57-02:00</DataEmissao><Servico><Valores><ValorServicos>1600</ValorServicos></Valores></Servico>
<PrestadorServico><IdentificacaoPrestador><Cnpj>${P}</Cnpj></IdentificacaoPrestador></PrestadorServico></InfNfse></Nfse>${canc ? "<NfseCancelamento><Confirmacao><DataHora>2013-12-18T10:00:00</DataHora></Confirmacao></NfseCancelamento>" : ""}</ComplNfse>`;
  const x = `<env:Envelope xmlns:env="http://schemas.xmlsoap.org/soap/envelope/"><env:Body><ns2:ConsultarNfseEnvioResponse xmlns:ns2="http://www.betha.com.br/e-nota-contribuinte-ws"><ConsultarNfseResposta><ListaNfse>${um(55, true)}${um(56, false)}</ListaNfse></ConsultarNfseResposta></ns2:ConsultarNfseEnvioResponse></env:Body></env:Envelope>`;
  const r = lerXML(x);
  igual(r.notas.map((n) => [n.chave, n.cancelada]), [[`nfse:${P}:55`, true], [`nfse:${P}:56`, false]], "betha: ComplNfse em lista");
}
// 5. Substituição ABRASF: a substituída sai, a substituta fica
{
  const a = lerXML(abrasf2({ numero: 10, extraComp: "<NfseSubstituicao><SubstituicaoNfse><NfseSubstituidora>11</NfseSubstituidora></SubstituicaoNfse></NfseSubstituicao>" }));
  const b = lerXML(abrasf2({ numero: 11, extraInf: "<NfseSubstituida>010</NfseSubstituida>" }));
  igual(a.notas[0].substituida, true, "substituída marcada");
  igual(b.canceladas, [`nfse:${P}:10`], "a substituta aponta a substituída (sem zeros à esquerda)");
  const m = montarEmpresas([...a.notas, ...b.notas], [...a.canceladas, ...b.canceladas]);
  igual([m.empresas[0].notas_venda, m.empresas[0].vendas.reduce((s, v) => s + v.valor, 0), m.fora.substituidas], [1, 40000, 1], "só a substituta conta");
}
// 6. NFS-e nacional: a substituta (chSubstda) tira a substituída; evento 105102 também cancela
{
  const x = lerXML(nacional({ k: K1, valor: "1000.00" }));
  const y = lerXML(nacional({ k: K2, valor: "1200.00", extraDps: `<subst><chSubstda>${K1}</chSubstda><cMotivo>01</cMotivo></subst>` }));
  igual(y.canceladas, [`nfse:${K1}`], "chSubstda vira cancelada");
  const m = montarEmpresas([...x.notas, ...y.notas], [...x.canceladas, ...y.canceladas]);
  igual([m.empresas[0].vendas.reduce((s, v) => s + v.valor, 0), m.fora.canceladas], [1200, 1], "nacional: só a substituta");
  const ev = lerXML(`<pedRegEvento xmlns="http://www.sped.fazenda.gov.br/nfse"><infPedReg Id="PRE1"><chNFSe>${K1}</chNFSe><e105102><xDesc>Cancelamento de NFS-e por Substituicao</xDesc><chSubstituta>${K2}</chSubstituta></e105102></infPedReg></pedRegEvento>`);
  igual(ev.canceladas, [`nfse:${K1}`], "evento 105102");
  const desc = lerXML(nacional({ k: K3, valor: "1500.00", desconto: "<vDescCondIncond><vDescIncond>100.00</vDescIncond></vDescCondIncond>" }));
  igual(desc.notas[0].valor, 1400, "nacional: menos o desconto incondicionado");
}
// 7. Pedidos sem a nota (DPS, RPS), consulta vazia, CT-e e DSF não entram como venda
{
  igual(lerXML(`<DPS xmlns="http://www.sped.fazenda.gov.br/nfse"><infDPS Id="DPS1"><dhEmi>2026-03-02</dhEmi><prest><CNPJ>${P}</CNPJ></prest><valores><vServPrest><vServ>900</vServ></vServPrest></valores></infDPS></DPS>`), { naoConta: "pedido" }, "DPS sozinha");
  igual(lerXML(`<EnviarLoteRpsEnvio><LoteRps><ListaRps><Rps><InfDeclaracaoPrestacaoServico><Servico><Valores><ValorServicos>900</ValorServicos></Valores></Servico></InfDeclaracaoPrestacaoServico></Rps></ListaRps></LoteRps></EnviarLoteRpsEnvio>`), { naoConta: "pedido" }, "RPS sozinho");
  igual(lerXML(`<NFSe xmlns="http://www.sped.fazenda.gov.br/nfse"><infNFSe Id="NFS${K1}"/></NFSe>`).desconhecido, true, "consulta com infNFSe vazio");
  const cte = `<cteProc xmlns="http://www.portalfiscal.inf.br/cte"><CTe><infCte Id="CTe1"><ide><mod>57</mod></ide><emit><CNPJ>${P}</CNPJ></emit><infCTeNorm><infDoc><infNFe><chave>${"3".repeat(44)}</chave></infNFe></infDoc></infCTeNorm></infCte></CTe></cteProc>`;
  igual(lerXML(cte), { naoConta: "cte" }, "CT-e não vira NF-e");
  igual(lerXML(`<ns1:RetornoConsultaNotas xmlns:ns1="http://localhost:8080/WsNFe2/lote"><Notas><Nota><NumeroNota>1</NumeroNota><SituacaoRPS>N</SituacaoRPS></Nota></Notas></ns1:RetornoConsultaNotas>`), { naoConta: "nfse_dsf" }, "DSF reconhecido, não lido");
}
// 8. São Paulo: duas notas, uma cancelada; a chave nacional junta com a mesma nota baixada no portal nacional
{
  const nf = (n, status, k) => `<NFe xmlns=""><ChaveNFe><InscricaoPrestador>99999999</InscricaoPrestador><NumeroNFe>${n}</NumeroNFe><CodigoVerificacao>ABCD1234</CodigoVerificacao>${k ? `<ChaveNotaNacional>${k}</ChaveNotaNacional>` : ""}</ChaveNFe>
<DataEmissaoNFe>2026-10-29T18:19:15</DataEmissaoNFe><CPFCNPJPrestador><CNPJ>${P}</CNPJ></CPFCNPJPrestador><RazaoSocialPrestador>SERVICOS FICTICIOS LTDA</RazaoSocialPrestador>
<StatusNFe>${status}</StatusNFe><ValorServicos>2300.65</ValorServicos><ValorDeducoes>0</ValorDeducoes><CPFCNPJTomador><CNPJ>${T}</CNPJ></CPFCNPJTomador><RazaoSocialTomador>CLIENTE FICTICIO SA</RazaoSocialTomador></NFe>`;
  const sp = lerXML(`<RetornoConsulta xmlns="http://www.prefeitura.sp.gov.br/nfe"><Cabecalho Versao="2" xmlns=""><Sucesso>true</Sucesso></Cabecalho>${nf(49668, "N", K4)}${nf(49669, "C")}</RetornoConsulta>`);
  igual(sp.notas.map((n) => [n.chave, n.emit.doc, n.dest.doc, n.valor, n.data, n.cancelada]), [[`nfse:${K4}`, P, T, 2300.65, "2026-10-29", false], [`nfse:${P}:49669`, P, T, 2300.65, "2026-10-29", true]], "são paulo");
  const mesma = lerXML(nacional({ k: K4, valor: "2300.65" }));
  const m = montarEmpresas([...sp.notas, ...mesma.notas], []);
  igual([m.fora.repetidas, m.fora.canceladas, m.empresas[0].vendas.reduce((s, v) => s + v.valor, 0)], [1, 1, 2300.65], "a mesma nota nos dois portais conta uma vez");
  // Bauru: o mesmo desenho, com a data dentro da ChaveNFe e valor com vírgula
  const bauru = lerXML(`<NFe><Prefeitura>Bauru</Prefeitura><CPFCNPJPrestador><CNPJ>${P2}</CNPJ></CPFCNPJPrestador><ChaveNFe><NumeroNFe>1036</NumeroNFe><DataEmissaoNFe>2020-01-10</DataEmissaoNFe></ChaveNFe><StatusNFe>Ativa</StatusNFe><ValorServicos>1.250,00</ValorServicos></NFe>`);
  igual(bauru.notas.map((n) => [n.emit.doc, n.data, n.valor, n.cancelada]), [[P2, "2020-01-10", 1250, false]], "bauru");
}
// 9. IPM: valores com vírgula, data dd/mm/aaaa, situação pelo texto
{
  const ipm = (sit, k) => `<?xml version="1.0" encoding="ISO-8859-1"?><nfse><nf><numero_nfse>1536970</numero_nfse><data_nfse>29/09/2025</data_nfse><situacao_codigo_nfse>${sit === "Emitida" ? 1 : 2}</situacao_codigo_nfse><situacao_descricao_nfse>${sit}</situacao_descricao_nfse>
${k ? `<chave_acesso_nfse_nacional>${k}</chave_acesso_nfse_nacional>` : ""}<valor_total>1.144,63</valor_total><valor_desconto>44,63</valor_desconto></nf><prestador><cpfcnpj>${P}</cpfcnpj><cidade>7657</cidade></prestador><tomador><tipo>F</tipo><cpfcnpj>${PF}</cpfcnpj><nome_razao_social>PESSOA FICTICIA</nome_razao_social></tomador></nfse>`;
  const n = lerXML(ipm("Emitida", K1)).notas[0];
  igual([n.chave, n.emit.doc, n.dest.doc, n.valor, n.data, n.cancelada], [`nfse:${K1}`, P, PF, 1100, "2025-09-29", false], "ipm");
  igual(lerXML(ipm("Cancelada")).notas[0].cancelada, true, "ipm cancelada");
}
// 10. Nota Carioca: resposta SOAP com o XML escapado
{
  const dentro = abrasf2({ numero: 23 }).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const r = lerXML(`<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"><soap:Body><ConsultarNfseResponse xmlns="http://notacarioca.rio.gov.br/"><outputXML>&lt;ConsultarNfseResposta&gt;&lt;ListaNfse&gt;${dentro}&lt;/ListaNfse&gt;&lt;/ConsultarNfseResposta&gt;</outputXML></ConsultarNfseResponse></soap:Body></soap:Envelope>`);
  igual(r.notas.map((n) => [n.chave, n.valor]), [[`nfse:${P}:23`, 40000]], "nota carioca por SOAP");
}
// 11. Centi: DescricaoCancelamento preenchida; nota sem o valor do serviço fica de fora com aviso
{
  igual(lerXML(abrasf2({ extraInf: "<NfseSubstituida>0</NfseSubstituida><DescricaoCancelamento>Erro preenchimento</DescricaoCancelamento><DescricaoSubstituicao />" })).notas[0].cancelada, true, "centi cancelada");
  const sem = lerXML(abrasf2({ valores: "<ValorDeducoes>0</ValorDeducoes>" }));
  igual(sem.notas[0].valor, null, "sem ValorServicos: valor nulo, não zero");
  igual(montarEmpresas(sem.notas, []).fora.sem_valor, 1, "sem valor fica de fora");
}
// 12. Vários documentos no mesmo arquivo (listas exportadas de prefeitura)
{
  const r = lerXML(`<GerarNfseResposta><ListaNfse>${abrasf2({ numero: 1 })}</ListaNfse></GerarNfseResposta>\n<GerarNfseResposta><ListaNfse>${abrasf2({ numero: 2 })}</ListaNfse></GerarNfseResposta>`);
  igual(r.notas.map((n) => n.chave), [`nfse:${P}:1`, `nfse:${P}:2`], "duas raízes no mesmo arquivo");
}
// 13. NFC-e: cancelamento por substituição (110112)
{
  const ch = "35260" + P + "650010000000011000000019";
  const r = lerXML(`<procEventoNFe xmlns="http://www.portalfiscal.inf.br/nfe"><evento><infEvento Id="ID110112${ch}01"><chNFe>${ch}</chNFe><tpEvento>110112</tpEvento></infEvento></evento></procEventoNFe>`);
  igual(r.canceladas, [`nfe:${ch}`], "110112 cancela a NFC-e");
}
// 14. Diagnóstico: a estrutura do não reconhecido leva só nomes de campos e o namespace
{
  const r = lerXML(`<RetornoX xmlns="http://exemplo.gov.br/nfse" Id="${P}"><Cab><Ok>true</Ok></Cab><Lista><Nota cnpj="${T}"><Numero>1</Numero><Tomador>PESSOA FICTICIA</Tomador><Valor>1234.56</Valor></Nota></Lista></RetornoX>`);
  igual(r.estrutura, "{http://exemplo.gov.br/nfse} RetornoX › Cab, Lista › Ok, Nota › Numero, Tomador, Valor", "estrutura: nomes por nível");
  conferir(![P, T, "PESSOA", "1234", "true"].some((x) => r.estrutura.includes(x)), "estrutura: sem texto nem atributo");
  igual(lerXML("<a><b>sem fim").estrutura, "XML que não abre (incompleto ou malformado)", "estrutura: XML quebrado");
  // NF-e: a soma dos itens contra o bloco de totais
  const nf = (vprod) => `<nfeProc><NFe><infNFe Id="NFe${"3".repeat(44)}"><ide><mod>55</mod><dhEmi>2026-03-01</dhEmi><tpAmb>1</tpAmb></ide><emit><CNPJ>${P}</CNPJ></emit>
<det><prod><CFOP>5102</CFOP><vProd>100.00</vProd><vDesc>10.00</vDesc><vFrete>5.00</vFrete></prod></det><det><prod><CFOP>5102</CFOP><vProd>50.00</vProd></prod></det>
<total><ICMSTot><vProd>${vprod}</vProd><vFrete>5.00</vFrete><vSeg>0</vSeg><vDesc>10.00</vDesc><vOutro>0</vOutro></ICMSTot></total></infNFe></NFe></nfeProc>`;
  igual([lerXML(nf("150.00")).notas[0].confere, lerXML(nf("160.00")).notas[0].confere], [true, false], "NF-e: itens × total");
}
// 15. O lote conta o que não entra, por tipo
{
  const enc = (s) => new TextEncoder().encode(s);
  const r = await lerLote([
    { nome: "dps.xml", metodo: 0, dados: enc(`<DPS><infDPS><prest><CNPJ>${P}</CNPJ></prest></infDPS></DPS>`) },
    { nome: "cte.xml", metodo: 0, dados: enc(`<cteProc><CTe><infCte><ide/></infCte></CTe></cteProc>`) },
    { nome: "nota.xml", metodo: 0, dados: enc(abrasf2()) },
  ]);
  igual([r.notas.length, r.desconhecidos, r.nao_contam], [1, 0, { pedido: 1, cte: 1 }], "lote: pedido e CT-e contados à parte");
}
// 16. CNPJ alfanumérico (emitido desde jul/2026): as letras ficam, na nota, na chave e no CSV
{
  const A = "12ABC34501DE36", B = "12XYZ34501KW36"; // dígitos verificadores errados de propósito
  const nota = (emit, dest, n) => `<nfeProc><NFe><infNFe Id="NFe352608${emit}55001${String(n).padStart(9, "0")}1000000019"><ide><mod>55</mod><dhEmi>2026-11-03</dhEmi><tpAmb>1</tpAmb></ide>
<emit><CNPJ>${emit}</CNPJ><xNome>EMITENTE ${n}</xNome></emit><dest><CNPJ>${dest}</CNPJ><xNome>COMPRADOR</xNome></dest><det><prod><CFOP>5102</CFOP><vProd>100.00</vProd></prod></det></infNFe></NFe></nfeProc>`;
  const a = lerXML(nota(A, T, 1)).notas[0], b = lerXML(nota(B, T, 1)).notas[0];
  igual([a.emit.doc, b.emit.doc], [A, B], "CNPJ com letras inteiro");
  igual(montarEmpresas([a, b], []).empresas.length, 2, "dois CNPJ que só diferem nas letras são duas empresas");
  conferir(a.chave !== b.chave && a.chave === `nfe:352608${A}550010000000011000000019`, "a chave leva as letras: " + a.chave);
  const canc = lerXML(`<procEventoNFe><evento><infEvento Id="ID1101111"><chNFe>352608${A}550010000000011000000019</chNFe><tpEvento>110111</tpEvento></infEvento></evento></procEventoNFe>`).canceladas;
  igual(montarEmpresas([a, b], canc).fora.canceladas, 1, "o cancelamento acha a nota certa");
  igual(montarEmpresas([lerXML(nota(P, A, 3)).notas[0]], []).empresas[0].vendas[0].documento, A, "comprador com letras");
  igual(["12.abc.345/01de-36", "CNPJ " + P, "", "123.456.789-01"].map(documento), [A, P, "", "12345678901"], "documento digitado");
  igual(lerCSV(`cnpj_empresa;nome_empresa;tipo;data;documento;nome;valor\n12.ABC.345/01DE-36;NOVA;venda;2026-11-01;12.XYZ.345/01KW-36;OUTRA;10,00`).notas.map((n) => [n.empresa.doc, n.outro.doc]), [[A, B]], "CSV");
}
// 17. CFOP: transferência entre filiais não é venda; combustível e venda a exportadora são
{
  const casosCfop = { 5102: "venda", 5405: "venda", 5933: "venda", 5656: "venda", 6502: "venda", 5124: "venda", 5151: "outro", 5152: "outro", 1152: "outro", 5910: "outro", 5551: "outro",
    5202: "devolucao", 5411: "devolucao", 5413: "devolucao", 5661: "devolucao", 1202: "devolucao", 1504: "devolucao", 1102: "compra", 1403: "compra", 1652: "compra", 1556: "outro", 4102: "outro", "": "outro" };
  igual(Object.keys(casosCfop).map(operacao), Object.values(casosCfop), "operação por CFOP");
}

console.log(`${casos - falhas} de ${casos} conferências ok`);
if (falhas) process.exit(1);
