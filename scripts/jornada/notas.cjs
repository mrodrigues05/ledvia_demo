// Notas fiscais fictícias para a jornada "quando dá errado": uma NF-e de venda e o XML do cancelamento dela.
// Tudo inventado: CNPJ de exemplo, chave com dígito verificador calculado aqui, ambiente de produção (tpAmb 1).

/** Dígito verificador da chave de acesso (módulo 11, pesos 2 a 9 da direita para a esquerda). */
function dv(chave43) {
  let soma = 0;
  [...chave43].reverse().forEach((d, i) => { soma += Number(d) * (2 + (i % 8)); });
  const r = soma % 11;
  return r < 2 ? 0 : 11 - r;
}

/** Chave de 44 dígitos: UF 35, AAMM, CNPJ do emitente, modelo 55, série 1, número, emissão normal e código. */
function chave({ cnpj, competencia, numero }) {
  const aamm = competencia.slice(2, 4) + competencia.slice(5, 7);
  const base = `35${aamm}${cnpj}55001${String(numero).padStart(9, "0")}1${String(numero * 7919).padStart(8, "0").slice(-8)}`;
  return base + dv(base);
}

const reais = (c) => (c / 100).toFixed(2);

/** NF-e de venda (CFOP 5101) emitida pelo cliente, já autorizada (cStat 100). */
function nfeVenda({ cnpj, nome, destCnpj, destNome, competencia, dia, numero, centavos, produto }) {
  const ch = chave({ cnpj, competencia, numero });
  const quando = `${competencia}-${String(dia).padStart(2, "0")}T10:00:00-03:00`;
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<nfeProc xmlns="http://www.portalfiscal.inf.br/nfe" versao="4.00"><NFe><infNFe Id="NFe${ch}" versao="4.00">
<ide><cUF>35</cUF><natOp>Venda</natOp><mod>55</mod><serie>1</serie><nNF>${numero}</nNF><dhEmi>${quando}</dhEmi><tpNF>1</tpNF><tpAmb>1</tpAmb></ide>
<emit><CNPJ>${cnpj}</CNPJ><xNome>${nome}</xNome></emit>
<dest><CNPJ>${destCnpj}</CNPJ><xNome>${destNome}</xNome></dest>
<det nItem="1"><prod><cProd>1</cProd><xProd>${produto}</xProd><NCM>19059090</NCM><CFOP>5101</CFOP><qCom>1</qCom><vProd>${reais(centavos)}</vProd><indTot>1</indTot></prod>
<imposto><ICMS><ICMSSN102><orig>0</orig><CSOSN>102</CSOSN></ICMSSN102></ICMS><PIS><PISOutr><CST>49</CST></PISOutr></PIS></imposto></det>
<total><ICMSTot><vProd>${reais(centavos)}</vProd><vDesc>0.00</vDesc><vFrete>0.00</vFrete><vSeg>0.00</vSeg><vOutro>0.00</vOutro><vNF>${reais(centavos)}</vNF></ICMSTot></total>
</infNFe></NFe><protNFe versao="4.00"><infProt><tpAmb>1</tpAmb><chNFe>${ch}</chNFe><dhRecbto>${quando}</dhRecbto><cStat>100</cStat><xMotivo>Autorizado o uso da NF-e</xMotivo></infProt></protNFe></nfeProc>
`;
  return { chave: ch, xml: Buffer.from(xml) };
}

/** Evento de cancelamento (110111) homologado pela Sefaz, dias depois da emissão. */
function cancelamento({ chave: ch, cnpj, competencia, dia }) {
  const quando = `${competencia}-${String(dia).padStart(2, "0")}T16:00:00-03:00`;
  return Buffer.from(`<?xml version="1.0" encoding="UTF-8"?>
<procEventoNFe xmlns="http://www.portalfiscal.inf.br/nfe" versao="1.00"><evento versao="1.00"><infEvento Id="ID110111${ch}01">
<cOrgao>35</cOrgao><tpAmb>1</tpAmb><CNPJ>${cnpj}</CNPJ><chNFe>${ch}</chNFe><dhEvento>${quando}</dhEvento><tpEvento>110111</tpEvento><nSeqEvento>1</nSeqEvento><verEvento>1.00</verEvento>
<detEvento versao="1.00"><descEvento>Cancelamento</descEvento><nProt>135000000000001</nProt><xJust>Pedido desfeito pelo comprador antes da entrega</xJust></detEvento>
</infEvento></evento><retEvento versao="1.00"><infEvento><tpAmb>1</tpAmb><cStat>135</cStat><chNFe>${ch}</chNFe><tpEvento>110111</tpEvento></infEvento></retEvento></procEventoNFe>
`);
}

module.exports = { nfeVenda, cancelamento, chave, dv };
