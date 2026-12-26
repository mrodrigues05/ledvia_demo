# Conferência do leitor da calculadora com XML reais

A calculadora pública (`site/decisao-de-marco/notas.js`) foi escrita a partir dos leiautes
oficiais e testada com notas fictícias. Para saber se ela lê o que existe de verdade, estas
ferramentas baixam XML fiscais publicados em repositórios abertos do GitHub (exemplos de
bibliotecas, testes, notas de demonstração) e comparam a leitura da página com uma leitura de
referência independente, em Python, que segue o caminho explícito de cada campo em cada leiaute.

Os XML baixados **não entram no repositório**: são de terceiros e muitos trazem CNPJ de empresas
reais. O que fica aqui são as ferramentas; os casos encontrados viraram testes com dados
fictícios em `scripts/site/testar-leitura.mjs`.

## Como rodar

```bash
A=/caminho/novo/acervo        # pasta vazia, só para os arquivos baixados
python3 -I scripts/site/acervo-xml/coletar.py "$A"            # usa o gh autenticado; 1 a 2 mil arquivos
node scripts/site/acervo-xml/ler.mjs site/decisao-de-marco/notas.js "$A" calc.json
python3 -I scripts/site/acervo-xml/referencia.py "$A" ref.json
python3 -I scripts/site/acervo-xml/placar.py calc.json ref.json     # certas, erradas, não lidas
python3 -I scripts/site/acervo-xml/comparar.py "$A" calc.json ref.json   # arquivo a arquivo, com exemplos
```

O app tem o seu próprio leitor, em Rust (`dados/src/fontes/notas_xml.rs`). Para conferir que os dois
leem a mesma coisa, nota a nota:

```bash
cargo run --release -p dados --example ler_acervo -- "$A" app.json
node scripts/site/acervo-xml/comparar-app.mjs calc.json app.json     # dezembro de 2026: 763 de 763
```

Os arquivos baixados são dados, nunca código: ficam numa pasta própria, o Python roda com `-I`
e nada dentro dela é executado.

## Resultado de dezembro de 2026

1.054 arquivos de 277 repositórios. Entre as NF-e, 247 têm protocolo de autorização da Sefaz (2009 a
2026, 139 delas de 2024 em diante).

| | Antes da conferência | Depois |
|---|---|---|
| NF-e e NFC-e iguais à referência | 351 | 351 |
| CT-e que virava NF-e fantasma (a chave citada no frete) | 93 | 0 |
| NFS-e iguais à referência | 309 | 390 |
| NFS-e lidas com erro | 40 | 2 |
| NFS-e não lidas | 56 | 0 notas reais (4 eram pedidos de consulta vazios) |
| Pedido de nota (DPS/RPS) contado como venda | 66 | 0 |
| Eventos de cancelamento iguais | 144 de 146 | 145 de 146 |

O que mudou no leitor:

- prestador da ABRASF 2.x só na declaração (GISS e outros: a nota de Maringá saía sem CNPJ);
- `<Cpf>` preenchido ao lado de `<Cnpj></Cnpj>` vazio (Thema): pega o documento preenchido;
- nota substituída (ABRASF e nacional) sai, a substituta conta;
- São Paulo, Bauru e IPM passaram a ser lidos; a mesma nota baixada no portal nacional e no
  da prefeitura conta uma vez;
- resposta SOAP com o XML escapado (Nota Carioca);
- DPS/RPS, CT-e, MDF-e e o leiaute antigo da DSF são reconhecidos e listados no resumo como
  "não entram na conta", em vez de sumirem ou virarem venda;
- `DescricaoCancelamento` preenchida (Centi) marca a nota como cancelada; nota sem o campo do
  valor do serviço fica de fora com aviso, em vez de entrar como R$ 0.

CNPJ alfanumérico: a primeira conferência não viu que as duas leituras apagavam as letras (a
referência repetia o erro). O acervo tem 5 NF-e de exemplo com emitente assim; hoje o CNPJ, a
chave e o dígito verificador das 5 conferem, e os dois leitores usam a regra da Receita.

O que sobra, de propósito:

- 2 NFS-e nacionais de exemplo trazem o desconto incondicionado fora do lugar do leiaute; a
  página desconta, a referência não. 1 NF-e de exportação: a referência usa o `idEstrangeiro`
  como documento, a página trata o comprador como sem CNPJ (certo: ele não toma crédito).
- 27 NF-e feitas à mão têm itens que não somam o total da nota (a Sefaz rejeitaria); a página
  soma os itens, como nas notas autorizadas.

Limites: são exemplos públicos, não a pasta de um escritório. Falta rodar com a pasta real de
clientes no piloto, principalmente NFS-e de prefeituras com leiaute próprio que não apareceram
aqui. As regras estão no item 29 de `docs/piloto/regras-para-validar.md`.
