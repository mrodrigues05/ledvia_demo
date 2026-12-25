# Acompanhamento do piloto (semanas 2 a 4 e dia 30)

**Para quem:** o fundador e o sócio. **Regra de ouro:** toda divergência numérica vira teste
automático antes de ser corrigida.

## O que a equipe registra no dia a dia

| O quê | Onde | Quem |
|---|---|---|
| Minutos gastos em cada revisão | Fechamento → revisar: "Quantos minutos levou esta revisão?" (opcional na tela, **obrigatório no piloto**) | quem revisa |
| Número errado que chegou a um cliente | Piloto → Ocorrências de qualidade → "Número errado chegou ao cliente" | o sócio, na hora (a página Piloto é só dele: a equipe avisa) |
| Erro pego na revisão | Piloto → Ocorrências de qualidade → "Erro pego na revisão" | o sócio, com o que a equipe contar |
| Alerta do fechamento que gerou ação ou não | "Este alerta gerou ação?", abaixo de cada alerta no Fechamento | quem revisa |
| Proposta do agente aprovada ou recusada | Ajustes do fechamento (fica registrado sozinho) | quem decide |

Um registro de **número errado ao cliente** põe o veredito em "parar": o piloto para até a
causa estar entendida e corrigida.

## Conversa semanal (30 minutos)

1. **Página Piloto (5 min):** veredito, os cinco critérios e quanto falta de amostra.
2. **Divergências (10 min):** a tabela abaixo, uma linha por diferença, com a causa e a ação.
3. **Textos editados (5 min):** o que a equipe mudou no texto do fechamento e por quê; é o
   critério "revisados sem editar".
4. **Propostas recusadas (5 min):** por que o agente errou; vira regra ou teste.
5. **Próxima semana (5 min):** clientes que faltam, dados pendentes, regras a validar.

## Tabela de divergências

| Data | Cliente | Mês | Número | Ledvia | Escritório | Diferença | Causa | Ação | Teste |
|---|---|---|---|---|---|---|---|---|---|
| | | | | | | | dado faltando / mapeamento / regra contábil / erro de código | | sim/não |

Causas e o que fazer:

- **Dado faltando** (extrato de uma conta, mês sem planilha): pedir ao cliente pelas Pendências.
- **Mapeamento** (categoria do ERP no grupo errado da DRE): corrigir no Plano de contas; a
  correção do contador fica guardada e vale nas próximas leituras.
- **Regra contábil diferente:** marcar na [lista de regras](regras-para-validar.md) e virar
  configuração ou teste.
- **Erro de código:** teste automático que reproduz o caso, correção, nova versão.

## Dia 30: a decisão

Marque 45 minutos com o sócio. Leve:

1. **Página Piloto** do período, com o veredito calculado: continuar, ajustar, parar ou
   medindo (falta amostra). Exporte o CSV por cliente (botão "Exportar CSV").
2. **Fechamentos a mais com a mesma equipe:** o bloco do topo da página Piloto, com a conta
   ("Ver a conta"). Antes do dia 30, preencha em Parâmetros os fechamentos por mês da carteira
   inteira e o honorário médio por cliente que o escritório cobra: a página converte os minutos
   poupados em fechamentos e em R$ por mês, com um cenário conservador (p75). A mediana de
   minutos por cliente fica no CSV.
3. **Dinheiro encontrado:** Piloto → Oportunidades levadas ao cliente e Carteira → Valor
   entregue, em R$.
4. **Decisão de março de 2027** (Oportunidades): a lista dos clientes do Simples do escritório,
   pronta para a janela de 01 a 31/03. Para cada cliente, a página **Diagnóstico do cliente** sai
   em PDF ou em texto, no nome do escritório, para ele levar.
5. **Divergências:** quantas houve, quantas viraram teste, quantas seguem abertas.

E faça as duas perguntas que decidem o produto:

- "Vocês usariam pagando?" (meta do [plano de lançamento](../PLANO-LANCAMENTO.md): sim, com
  preço dito).
- "Quanto pagariam por cliente fechado?"

Para a conversa de preço, a conta com os números do piloto. A página Piloto faz tudo sozinha:
a capacidade e, no bloco **Preço por cliente fechado**, o valor por cliente, o teto e o que fica
com o escritório, com o extrato dos clientes que entrariam na cobrança:

```
horas da equipe hoje       = fechamentos por mês × minutos no mês zero ÷ 60
fechamentos que cabem      = fechamentos por mês × minutos no mês zero ÷ mediana dos minutos medidos
                             (arredondado para baixo; conservador: com o p75 no lugar da mediana)
fechamentos a mais         = fechamentos que cabem − fechamentos por mês
honorários que cabem       = fechamentos a mais × honorário médio por cliente
horas poupadas por cliente = (minutos no mês zero − mediana dos minutos medidos) ÷ 60
valor por cliente no mês   = horas poupadas × custo da hora da equipe (dito pelo escritório)
teto do preço              = o menor entre o valor com o p75 dos minutos e o adicional por cliente
                             que o escritório já paga às plataformas
fica com o escritório      = valor por cliente − preço por cliente fechado
```

"Fechamentos a mais" é capacidade: vira receita quando o escritório preenche o tempo com
clientes novos. Diga assim na conversa, sem prometer o valor.

O preço proposto fica abaixo desse valor e abaixo do adicional por cliente das plataformas que
o escritório já paga.

## Saídas possíveis

| Veredito | O que acontece |
|---|---|
| Continuar | proposta de preço por cliente fechado; ampliar para mais clientes |
| Ajustar | mais 30 dias com as correções combinadas e a mesma régua |
| Medindo | mais um ciclo de fechamento para chegar a 5 casos por critério |
| Parar | exportação completa para o escritório e exclusão dos dados, como no termo e no DPA |
