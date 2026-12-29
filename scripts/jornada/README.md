# Jornada do mês

Usa o sistema como um contador, só pela tela: cria um cliente, envia uma planilha bagunçada, trata as pendências,
pede uma informação ao cliente, aprova o mês, baixa Excel e PDF e entra como o cliente, no celular.

   cargo build -p backend && (cd frontend && npm run build)
   node scripts/jornada/mes.cjs

- `BACKEND` e `FRONTEND_DIST` apontam outro binário e outra pasta de telas. `FOTOS` escolhe onde ficam as imagens.
- Sobe um servidor próprio, com banco novo, sem chave de IA, sem agendador e sem acesso à internet; apaga tudo no fim.
- A API só é usada para criar o escritório. Leva cerca de meio minuto.
- O texto do PDF só é conferido se o `pdftotext` estiver instalado.

**Falha** quando um passo trava (diz o passo e guarda `travou.png`) ou quando um número da tela, do Excel ou do PDF
é diferente da soma da planilha, feita à parte em `planilha.cjs`.

**Defeitos já relatados** aparecem no fim como "ainda" ou "SUMIU" e não derrubam a jornada. Com `ESTRITO=1`, derrubam.
Quando um sumir, troque o `defeito(...)` por uma conferência que falha.

A planilha (`planilha.cjs`) é fictícia e sempre dos três últimos meses: nomes informais, valores em texto, uma conta sem
grupo, um lançamento sem conta, um repetido, uma data que não existe e uma conta de luz quatro vezes maior.

# Quando dá errado

`erros.cjs` usa o mesmo servidor próprio e o mesmo jeito de clicar, mas para o que costuma dar errado no mês. Tem duas
empresas (a padaria e uma mercearia), porque arquivo trocado só existe quando há mais de uma.

   BACKEND=caminho FRONTEND_DIST=pasta node scripts/jornada/erros.cjs

- As mesmas variáveis de `mes.cjs` (`BACKEND`, `FRONTEND_DIST`, `FOTOS`, `ESTRITO`). `OLHAR=1` imprime o texto de cada
  tela importante e guarda uma imagem `olhar-*.png`, para quem for mudar o robô. Leva cerca de um minuto.
- A padaria começa com a planilha já corrigida de `planilha.cjs` (sem o repetido e sem a data que não existe), com a venda
  por encomenda citando a nota "NF 1207". Os defeitos já relatados em `mes.cjs` não são repetidos aqui.
- Arquivos novos: `arquivos-errados.cjs` (a planilha da mercearia em CSV, a planilha de um mês só, trocar um valor, tirar
  uma linha) e `notas.cjs` (NF-e de venda e o XML do cancelamento, fictícios, com chave e dígito calculados).

As situações, na ordem em que rodam (o número é o do passo na saída):

- **2. Outro mês**: a mercearia manda outubro de novo com o nome de novembro; depois manda o novembro certo com o mesmo nome.
- **3. Reenvio corrigido**: a padaria manda a mesma planilha com a conta de luz corrigida.
- **4. Extrato com o que a planilha não tem**: o OFX traz um PIX de R$ 890,00; o escritório pergunta ao cliente.
- **5. Cliente responde errado**: a resposta não serve; o escritório tenta pedir de novo; o cliente corrige pelo mesmo link;
  o PIX é lançado em Ajustes.
- **Mês aprovado**: novembro é aprovado e a cliente vê o lucro no celular (390 px).
- **6. Nota cancelada**: chegam a NF-e da encomenda e, depois, o XML do cancelamento, com o mês já aprovado.
- **7. Reabrir**: a planilha sem a venda cancelada; o mês é reaberto, gerado e aprovado de novo; a cliente vê o lucro novo.
- **1. Outro cliente**: a planilha da mercearia é enviada com a padaria aberta, com o nome no título (a prévia avisa e propõe a
  mercearia) e sem ele (gravada na padaria por engano). Depois, "Desfazer esta importação" em Fontes tira só o que veio
  dela, com o mês aprovado avisado, e o painel volta ao número da padaria.

No fim, cada situação diz se foi resolvida só pela tela, com quantos cliques (contando as idas ao painel para conferir) e
se os números bateram com a soma feita por fora. **Falha** quando um passo trava ou quando um número difere da conta por
fora sem ser a consequência de um defeito anotado. Os defeitos aparecem com a imagem; com `ESTRITO=1`, derrubam.
Quando um sumir, troque o `defeito(...)` por uma conferência que falha.

# O lado do cliente

`cliente.cjs` faz o que o cliente faz num celular (iPhone 13, 390 px), em tema claro e depois escuro, sobre a demonstração
de `servidor.cjs` (outubro aprovado, um pedido enviado): entra pelo link do WhatsApp e responde um item com texto e outro
com a foto do comprovante; entra com senha e vê o mês; responde em Pedidos; abre Pagar e a conta do DAS; pergunta a receita.

   BACKEND=caminho FRONTEND_DIST=pasta node scripts/jornada/cliente.cjs

- Em cada tela procura rolagem lateral, botão fora da tela, alvo de toque menor que 44 px (link no meio do texto não conta),
  texto cortado ou que vaza do botão. Cada achado vira `defeito(...)` com as telas e a imagem `cliente-<tela>-<tema>.png`.
- Os números (vendas, custos, lucro, DAS, contas vencidas, a resposta do Perguntar) são comparados com os do escritório.
- Defeitos já corrigidos estão em `CORRIGIDOS`: se voltarem, a jornada falha. Leva cerca de 25 segundos.

# Medidas

`mes.cjs`, `erros.cjs` e `cliente.cjs` contam cliques, campos e telas de cada etapa e imprimem no fim a tabela
"etapa | cliques | campos | telas" e a etapa que mais pesa (cliques + campos + telas). Quando a jornada vai até o fim,
gravam em `medidas.json`, uma chave por robô, e avisam "PIOROU" se uma etapa pesa mais de 20% do que na medida anterior.
Comite o `medidas.json` junto com a entrega, para a próxima comparar.
