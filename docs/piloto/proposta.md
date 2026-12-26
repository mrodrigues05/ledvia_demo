# Piloto Ledvia: mais fechamentos com a mesma equipe, medidos em 30 dias

> Texto-fonte da proposta. A versão para enviar é o PDF `docs/Ledvia-proposta-piloto.pdf`
> (gerado de `docs/piloto/proposta.html` com `node docs/piloto/gerar.js`), com o mesmo conteúdo.

**A Ledvia prepara o fechamento de 5 a 10 clientes seus com cada número calculado em código e
a conta ao lado. A sua equipe revisa e aprova. No dia 30, vocês sabem quanto tempo pouparam e
quanto dinheiro encontraram para os clientes. Sem custo durante o piloto.**

## Cada número com a conta ao lado

Exemplo da decisão de março de 2027 com duas empresas fictícias da demonstração:

| Empresa | Indicação | Valor no semestre (julho a dezembro de 2027) |
|---|---|---|
| Padaria Pão Dourado (Simples, Anexo I, até 44% das vendas a empresas) | Ficar no DAS | R$ 22.056,40 a mais de imposto se recolher por fora; o crédito extra aos compradores, no máximo R$ 21.660,86, não compensa |
| Traço Fino Projetos (Simples, Anexo V, até 84% das vendas a empresas) | Confirmar os compradores | R$ 23.311,23 a mais de imposto, contra um crédito aos clientes que vai de R$ 0,00 a R$ 26.829,90: depende de quantos deles estão no Simples, que não toma crédito cheio |

A conta da padaria:
1. Vendas de 12 meses: R$ 496.531,18 sem crédito (consumidor, CPF) e R$ 393.768,48 a confirmar
   (empresa de regime desconhecido ou comprador sem identificação).
2. Parte das vendas a empresas que tomam crédito: entre 0% e 44,2%. A indicação é a mesma nas duas pontas.
3. No DAS, R$ 91.814,82 por ano; por fora, R$ 135.927,62. Diferença: R$ 44.112,80 por ano,
   R$ 22.056,40 no semestre.

Alíquotas de 2027: CBS 10,4% e IBS 0,1%. Como toda regra tributária da Ledvia, esta é validada
pelo contador do escritório na primeira semana.

## O que pedimos

1. **5 a 10 clientes com dados:** extrato OFX de todas as contas e o movimento do ERP (Omie,
   Conta Azul ou Bling) ou planilhas. Para os clientes do Simples, 12 meses de faturamento.
2. **Um mês que vocês já fecharam,** para conferirmos juntos número a número antes de qualquer
   fechamento novo.
3. **30 minutos por semana** e anotar, ao revisar cada fechamento, quantos minutos levou.

## Os 30 dias

| Quando | O quê |
|---|---|
| Dia 0 | 1 hora com o sócio: contas da equipe, clientes escolhidos, minutos de hoje por fechamento (o mês zero) |
| Semana 1 | Dados importados; o mês já fechado conferido com o balancete de vocês; o contador valida as regras de cálculo |
| Semanas 2 e 3 | Fechamento do mês corrente pela Ledvia: checklist, papéis de trabalho, ajustes propostos, texto ao cliente; a equipe revisa e aprova |
| Semana 4 | Oportunidades em R$ levadas aos clientes; lista da decisão de março de 2027 para os clientes do Simples |
| Dia 30 | Resultado medido e decisão conjunta: continuar, ajustar ou parar |

Exemplo: começando em 11/01/2027, conferimos dezembro de 2026,
fechamos janeiro (5º dia útil: 05/02) e decidimos em 10/02. Quando a janela do Simples abrir
(01 a 31/03/2027), a decisão de cada cliente já está pronta.

## O que vocês recebem

- **Checklist de fechamento** por cliente: o que falta, com prazo em dia útil e o valor em jogo;
  11 conferências são automáticas.
- **Papéis de trabalho:** a conciliação de cada conta patrimonial; a do banco sai sozinha.
  Preparado por um, revisado por outro.
- **Ajustes propostos pelo agente:** tarifa ou IOF sem lançamento, título sem conta, provisão de
  despesa que não veio. Nada entra sem aprovação, e tudo pode ser desfeito.
- **Fechamento com texto ao cliente:** os números vêm do cálculo; a IA só escreve, e um
  verificador barra qualquer número que não bata. O contador revisa antes de liberar.
- **Oportunidades em R$:** fator R, despesas acima do padrão, recebíveis vencidos, falta de caixa
  nas próximas 13 semanas, cada uma com a conta e a mensagem pronta para o cliente.
- **Decisão de março de 2027:** para cada cliente do Simples, ficar com IBS/CBS no DAS ou
  recolher por fora, com o valor no semestre.
- **Pedidos ao cliente:** documento ou explicação pedidos por link (e WhatsApp), com a resposta
  entrando conferida.

## Como decidimos, juntos, no dia 30

A página Piloto calcula os critérios a partir do que o sistema registra. Com menos de 5 casos,
o critério fica "sem dados", nunca "atingiu". O custo da IA é problema nosso e fica fora da
régua.

| Critério | Meta |
|---|---|
| Queda no tempo de revisão, contra o mês zero | pelo menos 40% |
| Fechamentos revisados sem editar o texto | pelo menos 60% |
| Propostas do agente aprovadas pela equipe | pelo menos metade |
| Número errado que chegou a um cliente | nenhum: um só para o piloto |

## O que a Ledvia não faz

- Não substitui o sistema contábil nem transmite obrigações (PGDAS-D, SPED, eSocial).
- O DAS que mostramos é uma estimativa para planejar; o oficial é o do PGDAS-D.
- As regras contábeis e tributárias são as de um escritório típico até o contador de vocês
  validá-las, na primeira semana.

## Segurança e dados

- As contas são feitas no servidor da Ledvia. A IA (API da Anthropic) recebe os números do mês, as
  perguntas, os dados que consulta para responder e um trecho das planilhas a ler; ela não faz conta.
- Cada escritório só enxerga os próprios clientes; o cliente final, só a própria empresa.
- Senhas com argon2id, segundo fator no login, credenciais de ERP cifradas, auditoria de toda
  ação e cópia de segurança diária fora do servidor.
- Termo do piloto e Acordo de Tratamento de Dados (LGPD) assinados antes de qualquer dado real.

## Depois do dia 30

- **Continuar:** propomos um preço por cliente fechado, calculado a partir das horas medidas no
  piloto.
- **Ajustar:** mais 30 dias com as correções combinadas, mesma régua.
- **Parar:** vocês exportam tudo e nós apagamos os dados.

**Próximo passo:** escolher a data do dia 0 e os 5 a 10 clientes. É só responder a quem enviou
esta proposta.
