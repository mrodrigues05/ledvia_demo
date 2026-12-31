# O que o escritório manda para a Ledvia rodar

Rascunho para o fundador enviar ao contador. Nada foi enviado.

## 1. Mensagem pronta (copiar e colar)

> Oi! Para a Ledvia fechar o mês dos seus clientes sozinha e te entregar só a planilha para conferir, preciso de três coisas.
>
> **Uma vez só, para começar:**
> 1. A lista de clientes exportada do seu sistema (Domínio, Questor, Alterdata ou Excel). Assim você não digita nada.
> 2. Para cada cliente, o último balancete fechado, ou o SPED ECD do ano passado, para os saldos de abertura.
> 3. As receitas dos últimos 12 meses (pode ser o PGDAS-D de cada mês) e a folha dos últimos 12 meses, para o RBT12 e o fator R.
>
> **Todo mês, por cliente:**
> 1. Notas emitidas e recebidas em XML. Pode ser um .zip com tudo, inclusive as canceladas. Com o certificado A1 a Ledvia busca as notas sozinha.
> 2. Extrato de todas as contas: banco, cartão e aplicação. O melhor é OFX; CSV, Excel e PDF também servem.
> 3. O resumo da folha exportado do seu sistema de folha.
> 4. As guias pagas: DAS, DARF, DCTFWeb e FGTS.
>
> **O que o cliente controla em planilha, se tiver:** contas a pagar e receber, livro caixa, vendas de maquininha e marketplace, empréstimos e compra de bens.
>
> Pode mandar do jeito que estiver: arquivo solto, .zip ou planilha bagunçada. O que a Ledvia não conseguir ler vira uma pendência com o nome do arquivo. Nenhum número é inventado.

## 2. Lista completa, por momento

| Quando | O quê | Formatos | Para que serve |
|---|---|---|---|
| Começo | Lista de clientes | Exportação do Domínio, Questor, Alterdata, Contmatic ou Excel | Cadastro da carteira sem digitar (L9) |
| Começo | Regime, anexos, CNAE, município, data de abertura | Vem na lista ou no cadastro | Qual imposto calcular |
| Começo | Saldos de abertura | Balancete (Excel, PDF ou CSV), SPED ECD | Balanço e resultado acumulado |
| Começo | Plano de contas do escritório | Excel, CSV ou SPED ECD | Lançar nas contas do próprio escritório |
| Começo | Receitas dos últimos 12 meses | PGDAS-D ou planilha | RBT12 e faixa do Simples |
| Começo | Folha dos últimos 12 meses | Resumo da folha ou planilha | Fator R (Anexo III ou V) |
| Começo | Parcelamentos ativos | Extrato do parcelamento ou planilha | Agenda de pagamentos e caixa |
| Começo, opcional | Certificado A1 do cliente | .pfx com senha | Buscar as notas no governo sozinha (L1) |
| Começo, opcional | Acesso ao ERP do cliente | Omie, Conta Azul ou Bling, conectado uma vez | Lançamentos chegam sozinhos |
| Mês | Notas emitidas e recebidas | XML de NF-e, NFC-e, NFS-e e CT-e, soltos ou em .zip, com os cancelamentos | Receita, compras, impostos e conferência receita × notas |
| Mês | Extratos | OFX, CSV, Excel, PDF; retorno CNAB de cobrança | Conciliação e caixa |
| Mês | Cartão de crédito e aplicações | OFX, CSV, Excel, PDF | Despesas e rendimentos |
| Mês | Resumo da folha | Excel ou CSV do sistema de folha | Lançamentos da folha e encargos (L7) |
| Mês | Guias pagas | PDF da guia ou comprovante | Conferir o que foi pago com o que foi calculado |
| Mês | Vendas de maquininha e marketplace | Relatório de recebíveis (CSV ou Excel) | Separar venda, taxa e repasse |
| Mês, se houver | Contas a pagar e receber, livro caixa | Qualquer planilha | Competência × caixa |
| Mês, se houver | Empréstimos e compra de bens | Contrato, planilha ou nota | Juros, principal e imobilizado |
| Ano | Estoque em 31/12 | Planilha | CMV e balanço |
| Ano | Informe de rendimentos financeiros | PDF | Conferir aplicações e IR |
| Ano | Dados para a DEFIS | Sócios, distribuição de lucros e ganho de capital | Rascunho da DEFIS (L6) |
| Ano | SPED do ano anterior | ECD, ECF, EFD ICMS/IPI e EFD-Contribuições | Saldos e conferência |

## 3. O que o contador não precisa mandar

- **Notas fiscais**, se o certificado A1 estiver cadastrado.
- **Lançamentos do ERP**, se o ERP estiver conectado.
- **Cálculo do imposto, conferências e relatório**: a Ledvia gera tudo em código e entrega o pacote de revisão (Excel com fórmulas e PDF guia de leitura).

## 4. Regra de ouro

Qualquer arquivo contábil entra pela mesma área de envio. A Ledvia reconhece o tipo pelo conteúdo, não pelo nome, e faz uma destas três coisas:

1. lê e confere ao centavo;
2. lê parte e diz o que faltou;
3. guarda o arquivo e cria uma pendência dizendo o que ele é e por que ainda não foi lido.

Nada é descartado em silêncio e nenhum valor é inventado.

A situação de cada formato (lido, em parte ou pendência) está na seção 5, que o agente X2 atualiza depois de testar cada um na demo.

## 5. Situação de cada formato

(preenchida pelo X2)
