# Entrada no piloto (semana 1)

**Para quem:** o fundador e o sócio do escritório. **Objetivo da semana:** de 5 a 10 clientes
com dados na Ledvia, o mês zero registrado e um mês já fechado pelo escritório conferido
número a número.

## Antes do dia 0 (fundador)

- [ ] Servidor no ar com HTTPS, réplica fora do servidor e um ensaio de restauração feito
      ([plano de lançamento](../PLANO-LANCAMENTO.md), seção 1).
- [ ] E-mail de convite e de "esqueci a senha" chegando na caixa de entrada.
- [ ] Chave da IA configurada e `cargo run -p backend --bin avaliar` passando.
- [ ] [Termo do piloto](../lgpd/termo-de-piloto.md) e [DPA](../lgpd/dpa.md) revisados pelo
      advogado e assinados pelo escritório. Sem isso, nenhum dado real entra.
- [ ] Data de início combinada. Exemplo: começar na segunda 11/01/2027 (dia 0), conferir
      **dezembro de 2026** (já fechado pelo escritório) e fechar
      **janeiro de 2027** pela Ledvia (prazo no 5º dia útil, 05/02/2027). O dia 30 cai em
      10/02/2027, antes da janela do Simples de 01 a 31/03/2027.

## Dia 0 com o sócio (1 hora)

O caminho tela a tela, até o primeiro mês aprovado, está em [primeiro dia](primeiro-dia.md).

1. **Conta do escritório:** cadastro, segundo fator do sócio e convite da equipe (quem prepara
   e quem revisa; o papel de trabalho exige pessoas diferentes).
2. **Escritório → Resultados → Parâmetros do piloto** (só o sócio vê): data de início; fechamentos que a equipe
   faz por mês na carteira inteira e honorário médio por cliente (para a página converter os
   minutos poupados em fechamentos a mais e em R$); o custo da hora da equipe e o que o
   escritório já paga por cliente às plataformas (para o teto do preço por cliente fechado). O
   preço da Ledvia por cliente fechado entra no dia 30, depois da conversa; ele também serve ao
   critério interno "custo da IA por CNPJ" (fora do veredito do escritório).
3. **Mês zero:** em Escritório → Resultados → Mês zero, um registro por cliente com os minutos que um
   fechamento leva hoje, sem a Ledvia (o número dito na primeira conversa; se o escritório
   tiver controle de horas, melhor). Sem o mês zero, o critério de tempo fica "sem dados".
4. **Modelo do checklist** (Checklist de fechamento): o sócio confere prazos e itens manuais (folha, guias, provisões) e
   acrescenta o que o escritório já faz.
5. **Dia do fechamento automático:** em Fechamentos → Fila do mês, escolher o dia do
   mês (1 a 28) em que os rascunhos do mês anterior são gerados. É dia corrido, não dia útil.

## Escolher os clientes (5 a 10)

Uma mistura que teste o produto de verdade:

| Quantos | Perfil | Por quê |
|---|---|---|
| 2 a 4 | Simples, comércio ou serviço, com ERP (Omie, Conta Azul ou Bling) | coleta automática desde o primeiro dia |
| 1 a 2 | Simples sujeito ao fator R (Anexo III ou V) | oportunidade de fator R e decisão de março |
| 1 a 2 | Lucro Presumido | PIS/Cofins seguem até 28/02/2027 (acordo homologado no STF em 21/12/2026, falta o Plenário) |
| 1 a 2 | Cliente que manda tudo por planilha ou extrato | leitura de planilha e conciliação pelo OFX |

Evite no piloto: empresa com mais de um anexo do Simples, receita com ST ou monofásico
relevante, filiais ou mais de um CNPJ consolidado. A estimativa do DAS não trata esses casos
(ver [regras](regras-para-validar.md), item 19).

## O que pedir de cada cliente

| Dado | Formato que a Ledvia lê | Para quê | Obrigatório? |
|---|---|---|---|
| Cadastro: CNPJ e regime (ao criar o cliente; **a tela ainda não deixa corrigir depois**), anexo do Simples (Impostos e cenários) e CNAE (comparação com o setor) | digitado na Ledvia | DAS estimado, benchmark | sim |
| Movimento do ERP (vendas, compras, contas a pagar e receber) | conexão com Omie, Conta Azul ou Bling (credencial do cliente, com autorização por escrito); ou planilha CSV/XLSX; ou planilha de qualquer formato (a IA lê a estrutura, o código aplica) | base do fechamento | sim |
| Extrato de **todas** as contas bancárias dos meses do piloto | OFX | conciliação, ajustes, papéis de trabalho; sozinho não monta a DRE | sim |
| Notas fiscais emitidas | XML de NF-e | conferir receita | não |
| 12 meses de faturamento anteriores | ERP ou planilha | RBT12 do DAS, fator R, decisão de março | sim, para clientes do Simples |
| CNPJ dos compradores | no cadastro do ERP ou na planilha | estimar quanto se vende a empresas (decisão de março) | não, mas melhora a estimativa |
| Balancete e DRE do mês de conferência, do sistema contábil do escritório | PDF ou planilha | comparar número a número | sim |
| Folha e pró-labore de 12 meses | planilha | fator R | sim, para o Anexo III/V |

Credenciais de ERP ficam cifradas e nunca saem numa exportação. Peça só o que está na tabela.

## Conferir o mês já fechado (dias 2 a 7)

Com os dados de dezembro importados, compare com o balancete e a DRE do escritório:

| Número | Onde ver na Ledvia |
|---|---|
| Receita bruta, deduções, custos, despesas por grupo e resultado | Fechamento e FP&A do mês |
| Saldo de cada conta bancária | Papéis de trabalho, conta do banco |
| Clientes e Fornecedores em aberto | Papéis de trabalho e Contabilidade (balancete) |
| DAS do mês (clientes do Simples) | Impostos e cenários (estimativa) |

Cada diferença entra na tabela de divergências do [acompanhamento](acompanhamento.md), com a
causa: dado faltando, regra de mapeamento, regra contábil diferente da do escritório ou erro
de código. **Meta: zero divergência sem explicação antes de fechar janeiro.**

## No fim da semana 1

- [ ] 5 a 10 clientes com fontes sem erro (Fontes de dados e Saúde dos dados).
- [ ] Mês zero registrado para todos.
- [ ] Dezembro conferido, com as divergências listadas e uma causa para cada.
- [ ] O contador do escritório com a [lista de regras](regras-para-validar.md) para validar.
- [ ] Primeira conversa semanal marcada.
