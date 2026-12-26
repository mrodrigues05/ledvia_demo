# Teste da calculadora com a pasta real de um escritório (20 minutos)

**Para quem:** o fundador, com o contador que faz o PGDAS-D dos clientes do Simples.
**Objetivo:** saber, com arquivos de verdade, (1) se a página lê os XML do escritório e
(2) se a receita que ela tira das notas bate com o RBT12 do PGDAS-D. Sair da conversa com o
**diagnóstico da leitura** colado numa mensagem.

A leitura já foi conferida com 1.054 XML reais e públicos (`scripts/site/acervo-xml/LEIA-ME.md`),
mas são exemplos de bibliotecas e testes, não a pasta de um escritório. O que falta descobrir
está nas prefeituras com leiaute próprio e nos hábitos de cada escritório (como exporta, o que
vem junto no .zip, o que falta).

## Quem convidar

Um escritório basta para a primeira rodada; três dão um retrato. Prefira, nesta ordem:

1. **Escritório de cidade média com clientes de serviço:** NFS-e de prefeitura com sistema
   próprio é o maior risco de leitura.
2. **Escritório com comércio:** NF-e e NFC-e em volume, devoluções, remessas.
3. **Clientes que vendem para outras empresas:** é onde a decisão de março muda o resultado.

Precisa ter pelo menos 3 clientes do Simples cujos XML de venda dos últimos 12 meses o
contador consiga juntar, e o RBT12 do último PGDAS-D deles.

## Convite

Mensagem para WhatsApp ou e-mail. Troque o que está entre colchetes e não acrescente número
que não foi medido.

> Oi, [nome]. Sou [seu nome] e estou construindo a Ledvia, uma ferramenta para escritórios de
> contabilidade. Montei uma calculadora da decisão de março de 2027 (IBS e CBS dentro ou fora
> do DAS): ela lê os XML de venda da carteira e mostra, cliente a cliente, o que muda no
> semestre, com a conta aberta. Roda no navegador, e os arquivos não saem do seu computador.
>
> Já conferi a leitura com mais de mil XML públicos, mas falta o teste que importa: a pasta de
> um escritório de verdade. Você toparia 20 minutos por vídeo, com os XML de venda de 3 a 5
> clientes do Simples e o RBT12 do último PGDAS-D deles? Você sai com a conta desses clientes
> pronta para a conversa de março, e eu saio com o que corrigir. Sem custo e sem cadastro.

## Antes da conversa

- [ ] O link da calculadora funcionando: o [artifact da decisão de março](https://claude.ai/artifact/8986368d-ac8a-4561-b8af-cfa78fefcb6b)
      compartilhado por você (ele nasce privado), ou o domínio, quando houver.
- [ ] Pedir ao contador, por escrito: os XML de venda (NF-e, NFC-e, NFS-e) de 12 meses de 3 a 5
      clientes, como o sistema emissor, a prefeitura ou o Portal Nacional da NFS-e entregarem
      (soltos ou em .zip, pode misturar), e o RBT12 do último PGDAS-D de cada um.
- [ ] Usar computador, não celular: a pasta de XML costuma estar no computador do escritório.
- [ ] **Não receber os arquivos.** Se o contador oferecer mandar a pasta, agradeça e explique
      que a ideia é justamente que ela não saia dele. Dado de cliente só com o termo e o DPA
      assinados (`docs/lgpd/`).

## Durante (20 minutos)

1. **O que é (2 min).** A conta é feita em código e pode ser refeita na tela ("Ver a conta"); a
   página não guarda nada e não manda nada para lugar nenhum. A indicação é um ponto de
   partida: a decisão é do contador com o cliente.
2. **Soltar os arquivos (8 min).** O contador compartilha a tela e solta a pasta na página.
   Anote o tempo até aparecer a lista e leia junto o resumo da leitura (o que ficou de fora e
   por quê, o que não entra na conta, arquivos não reconhecidos).
3. **Conferir com o PGDAS-D (6 min).** Em cada cliente, digitar o RBT12 do PGDAS-D e escolher o
   anexo certo. Abrir "Ver a conta" de pelo menos um. Antes de digitar, anotar o RBT12 que a
   página tirou das notas (aparece no campo, em cinza).
4. **Diagnóstico e opinião (4 min).** Abrir "Diagnóstico da leitura, para enviar à Ledvia",
   pedir que o contador leia o texto (é tudo o que vai: contagens, percentuais e nomes de
   campos) e o mande para você. Perguntar, cliente a cliente: "a indicação faz sentido? O que
   você faria?"

## O que anotar

| | Resposta |
|---|---|
| Escritório (cidade, nº de clientes do Simples) e data | |
| Como os XML foram juntados (sistema, portal, prefeitura) e quanto tempo levou | |
| Arquivos soltos e tempo até a lista aparecer | |
| Prefeituras das NFS-e | |
| RBT12 das notas ÷ RBT12 do PGDAS-D, por cliente (está no diagnóstico) | |
| Anexo sugerido: confirmado ou trocado (e para qual) | |
| A indicação faz sentido? Por quê? | |
| O que confundiu na tela | |
| Pediu algo que a página não faz? | |

## Como ler o resultado

As réguas abaixo são uma proposta para a primeira rodada; ajuste depois de ver os números.

| Medida | No diagnóstico | Bom | Se não for |
|---|---|---|---|
| Arquivos de nota reconhecidos | "Arquivos lidos" menos os "não reconhecidos" | 95% ou mais dos lidos | cada estrutura listada vira leitor novo |
| NF-e e NFC-e cujos itens não somam o total | "NÃO batem" | nenhuma | erro de leitura: a Sefaz não autoriza nota assim |
| NFS-e sem CNPJ, data ou valor | linha da NFS-e | nenhuma | leiaute municipal com campo em outro lugar |
| RBT12 das notas ÷ PGDAS-D, com 12 meses de XML | linha do RBT12 | entre 97% e 103% | perguntar: faltou nota? mês fora da janela? receita sem nota? |
| Anexo sugerido confirmado | linha do anexo | maioria | rever a regra 25 de `regras-para-validar.md` |

Diferença no RBT12 nem sempre é erro da página: o PGDAS-D usa os 12 meses antes do período de
apuração, e a página usa os 12 meses até o último mês com nota. Anote a explicação do contador.

## Depois

1. O diagnóstico chega por mensagem; não tem nome, CNPJ, valor em reais nem nome de arquivo.
2. Cada estrutura não reconhecida vira leitor na página **e** um caso fictício em
   `scripts/site/testar-leitura.mjs`, antes da próxima conversa. Rodar de novo a conferência com
   o acervo público para ver que nada piorou.
3. RBT12 fora da régua sem explicação do contador: investigar com ele, na próxima conversa, a
   lista de notas daquele cliente (na tela dele).
4. Mandar ao contador o que mudou. Se ele topar, o próximo passo é a primeira conversa do
   piloto ([roteiro](roteiro-conversa.md)).
