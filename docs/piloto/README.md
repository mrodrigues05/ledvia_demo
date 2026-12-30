# Kit do piloto

Tudo o que é preciso para levar um escritório de contabilidade do primeiro contato até a
decisão do dia 30. O produto já mede o piloto em código (página **Piloto**: mês zero,
critérios e veredito); este kit é o lado das pessoas.

| Peça | Para quem | Quando |
|---|---|---|
| [Proposta](proposta.md), em PDF (`docs/Ledvia-proposta-piloto.pdf`) e em [página](https://claude.ai/artifact/9iyYmrG41k7WwsX6DzGxce) para enviar por link (privada até ser compartilhada) | o escritório | depois da primeira conversa |
| [Vinte escritórios em uma semana](vinte-escritorios.md): nota de 0 a 5, mensagens prontas, rotina e [planilha](vinte-escritorios.csv) | o fundador | antes de tudo, para conseguir a primeira conversa |
| [Primeira abordagem](primeira-abordagem.md): pesquisa, buscas prontas, outras objeções e LGPD | o fundador | apoio aos vinte escritórios |
| [Dois níveis de preço](precos-dois-niveis.md): hipótese com a conta e as perguntas para três escritórios | o fundador | nas primeiras conversas; não muda a proposta |
| [Teste da calculadora com a pasta real](teste-da-calculadora.md): convite, 20 minutos e o diagnóstico da leitura | o fundador, com o contador | antes do piloto, ou como primeiro contato |
| [Roteiro da primeira conversa](roteiro-conversa.md) | o fundador | na primeira conversa (45 min) |
| [Termo do piloto](../lgpd/termo-de-piloto.md) e [DPA](../lgpd/dpa.md) (minutas) | o escritório, depois do advogado | antes de qualquer dado real |
| [Entrada no piloto](entrada.md) | o fundador e o sócio | dia 0 e semana 1 |
| [Primeiro dia](primeiro-dia.md): do cadastro ao primeiro mês aprovado, passo a passo | o sócio e a equipe | dia 0 |
| [Regras para o contador validar](regras-para-validar.md) | o contador responsável do escritório | semanas 1 e 2 |
| [Kit do contador](kit-do-contador.md): planilha para marcar e PDF de uma página, gerados das regras (`cargo run -p dados --bin kit_contador -- gerar pasta`); `... -- ler planilha.xlsx` lista o que voltou como Diferente ou Não sei | o contador responsável do escritório | semanas 1 e 2, antes das regras |
| [Acompanhamento](acompanhamento.md) | o fundador e o sócio | toda semana e no dia 30 |

## Ordem

1. Itens da seção 1 do [plano de lançamento](../PLANO-LANCAMENTO.md) prontos: servidor,
   e-mail, chave da IA e minutas revisadas pelo advogado.
2. Primeira conversa com o roteiro, usando a demo. Sair com clientes, data e mês zero.
3. Enviar a proposta, o termo e o DPA no mesmo dia.
4. Dia 0 e semana 1 com a lista de entrada; o contador recebe o kit do contador (planilha e PDF).
5. Conversa semanal e tabela de divergências até o dia 30.
6. Dia 30: veredito da página Piloto, fechamentos a mais com a mesma equipe (em R$ de
   honorários), R$ encontrados e a conversa de preço.

## Decisões que ainda são do fundador

- **Custo do piloto:** a proposta diz "sem custo". Mude se for cobrar.
- **Preço depois do piloto:** "por cliente fechado", calculado no dia 30 com as horas medidas;
  o valor não está escrito em lugar nenhum de propósito. A página Piloto faz a conta: o valor
  do tempo poupado por cliente fechado (com o custo da hora dito pelo escritório), o **teto**
  (o menor entre esse valor no cenário conservador e o que o escritório já paga por cliente às
  plataformas) e, com o preço que você escolher, quanto fica com o escritório. O extrato
  "Clientes fechados no período" é a lista que a cobrança usaria.
- **Preço da Ledvia por cliente fechado** (Piloto → Parâmetros): entra no dia 30. Também alimenta
  o critério interno de custo da IA, mostrado à parte e fora do veredito (o custo é problema
  nosso). Não confundir com o honorário médio por cliente, que é o que o escritório cobra e só
  serve para converter capacidade em R$.
- **Metas dos critérios:** as da proposta são as padrão da página Piloto (40%, 60%, 50%) e
  podem mudar em Piloto → Parâmetros antes do dia 0, nunca durante.
- **Quem faz e contato:** a proposta termina em "responder a quem enviou". Um bloco com o nome,
  a foto e a trajetória do fundador fortalece a peça (ver `docs/ESTRATEGIA-COMERCIAL.md`).

Para gerar o PDF de novo depois de mudar a proposta: `node docs/piloto/gerar.js` (precisa do
Playwright, de `frontend/node_modules` e de `pypdf`).
