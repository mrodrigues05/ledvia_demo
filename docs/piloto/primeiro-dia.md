# O primeiro dia na Ledvia

**Para quem:** o sócio do escritório e quem prepara os fechamentos. **Objetivo:** sair do cadastro
e chegar ao primeiro mês aprovado de um cliente, com o cliente vendo o resultado.

**Tempo:** reserve cerca de 1 hora com um cliente simples. É uma estimativa nossa: nenhum
escritório foi cronometrado ainda. O tempo de cada passo está na tabela do fim, com a mesma ressalva.

## O que ter em mãos

- [ ] O celular com um aplicativo autenticador (Google Authenticator, Microsoft Authenticator, 1Password).
- [ ] O e-mail de quem vai revisar. O papel de trabalho exige duas pessoas: uma prepara, outra revisa.
- [ ] De **um** cliente simples: razão social, CNPJ e regime tributário. No Simples, também o anexo.
- [ ] A planilha dos lançamentos dele (livro caixa, contas a pagar e receber ou relatório do ERP),
      com pelo menos dois meses, para haver comparação.
- [ ] O extrato **OFX** de todas as contas bancárias, do mesmo período.
- [ ] A DRE do mês, já fechada por vocês, para comparar número a número.

Dado real de cliente só entra depois do termo e do DPA assinados ([entrada no piloto](entrada.md)).

## Passo a passo

1. **Crie o escritório.** Nome, seu nome, e-mail e senha de pelo menos 10 caracteres.
2. **Ligue o segundo fator.** Leia o QR code com o aplicativo e digite o código. Guarde os 10 códigos
   de recuperação: eles aparecem uma vez só.
3. **Convide a equipe.** Na tela de boas-vindas, "Convide quem prepara e quem revisa", ou
   Escritório → Equipe e acesso → Novo acesso. A pessoa recebe um link que vale 72 horas.
4. **Cadastre o cliente.** Confira o CNPJ e o regime. Cliente criado direto pela planilha entra sem CNPJ e
   pode entrar sem regime: complete em **Editar cadastro**, no topo do cliente. Sem o regime não há decisão
   de março.
5. **Envie a planilha.** Uma por vez, em Documentos → Fontes de dados. Nada é gravado ainda. Confira:
   - em "Gravar em", se o cliente é o certo;
   - em "Contas", o grupo de cada uma. As **sem grupo** vêm primeiro: resolva todas. Uma venda sem grupo
     fica fora da receita bruta e do imposto estimado;
   - em "linhas ignoradas", se só saíram totais e saldos.

   Depois, "Gravar na base". O rascunho do último mês é gerado junto.
6. **Envie o extrato OFX** na mesma tela. Se aparecer "falta o saldo inicial", confira com o banco e use
   o valor sugerido. O extrato confere os lançamentos; sozinho, não monta a DRE.
7. **Resolva as pendências.** Fechamento → Checklist mostra o que falta e o valor em jogo. O caso comum é
   título pago sem conta bancária: Ajustes → "Rodar o agente" → conferir → "Aprovar os pendentes".
8. **Informe o anexo do Simples** em Impostos → Impostos e cenários.
9. **Confira o mês.** Fechamento → DRE e revisão. "Ver a conta" (no celular, toque no valor) mostra os
   lançamentos de cada linha. Compare com a DRE de vocês. Se a tela disser que os lançamentos mudaram,
   use "Gerar de novo".
10. **Aprove.** Abra o Checklist antes: a aprovação ainda não avisa se há item pendente. Depois,
    "Aprovar o mês" e "Confirmar revisão". Até aí, tudo é prévia. Dá para reabrir.
11. **Dê acesso ao cliente.** Equipe e acesso → Novo acesso → papel Cliente. Ele vê "Meu mês".

O próximo cliente entra em Carteira → **Novo cliente**.

## Se travar

| O que aparece | O que fazer |
|---|---|
| "Sem dados para este cliente ainda", depois de enviar o OFX | Falta a planilha ou o ERP. Quem só tem extrato lança os movimentos em Ajustes, escolhendo o mês |
| O convite não chegou | Olhar o spam; depois, Reenviar convite |
| Código do autenticador incorreto | Acertar o horário do celular (automático) e usar o código novo |
| CNPJ ou regime errado depois de criar | **Editar cadastro**, no topo do cliente. Se a troca mexer em nota fiscal já lida ou em mês aprovado, a tela diz o quê antes de salvar. O fechamento aprovado não muda; a edição fica na auditoria |
| Receita bruta zerada, com "Receitas não classificadas" | Contabilidade → Plano de contas → Não classificadas; depois, Gerar de novo |

---

## Para a Ledvia: como foi medido (26/12/2026)

Um robô (Playwright) percorreu o caminho num banco vazio, sem IA, com a padaria fictícia de
`avaliacao/planilhas/e01` e um OFX montado com os mesmos movimentos. **Chegou ao fim em 1366 px e em
390 px.** Os segundos são do robô, com pausas de script: não são tempo de pessoa. Servem só para mostrar
que a espera do sistema é pequena. "Interações" soma cliques e campos preenchidos.

| Etapa | Interações | Robô | Pessoa (estimativa, não medida) |
|---|---|---|---|
| Cadastro | 5 | 2 s | 2 min |
| Segundo fator | 5 | 3 s | 5 min |
| Convidar uma pessoa | 5 | 3 s | 2 min |
| Criar o cliente | 5 a 6 | 3 s | 3 min |
| Planilha: enviar, conferir e gravar | 3 | 3 s | 10 min |
| OFX e saldo inicial | 3 | 2 s | 5 min |
| Pendência (13 títulos sem banco) | 4 | 6 s | 5 min |
| Fechamento e Ver a conta | 3 | 3 s | 15 min |
| Aprovar | 2 | 3 s | 2 min |
| Acesso do cliente | 6 a 7 | 3 s | 2 min |

### O que ainda trava, em ordem

1. **O mês é aprovado sem a receita estar classificada.** Envie a planilha bagunçada
   (`scripts/demo/planilha_exemplo.py`), grave sem escolher os grupos e abra Studio Lume: receita bruta
   R$ 0,00, R$ 60.296,32 em "Receitas não classificadas", texto "Nenhuma pendência de qualidade de dados
   identificada", e a aprovação passa. Só o Checklist avisa. Causa: `motor/src/explicacao.rs` olha
   lançamentos sem categoria, não categorias sem grupo. Falta a pendência no texto, na fila e na aprovação.
2. **Um mês sem nenhum dado também é gerado e aprovado, tudo em zero.** Crie um cliente, não envie nada,
   Fechamento → Gerar → Aprovar. `POST /api/clientes/{id}/fechamentos` deveria recusar mês sem lançamento.
3. **Resolvido:** nome, CNPJ, regime e segmento podem ser editados (sócio e analista).
4. **Só com o OFX não há DRE.** Os movimentos viram ajustes, mês a mês, e quase todos pedem categoria à
   mão. A tela agora explica; o caminho continua longo.
5. **A aprovação não olha o checklist.** O mês foi aprovado com 6 de 14 itens pendentes e R$ 36.226,00 em
   jogo. Falta mostrar isso ao aprovar (`pages/Fechamento.tsx`).

Menores: no celular, o valor fica fora da tela em "Ver a conta" (`Recibo.tsx`); "crie um em Equipe e acesso"
não é link (`Fechamento.tsx`); o checklist dá "Extrato conciliado: feito" a quem não tem extrato
(`dados/src/checklist.rs`); `GET /simples` responde 400 quando falta o anexo, o que suja o registro de erros;
a mensagem do navegador para campo inválido segue o idioma do navegador.

### Não conferido

Conexão com ERP, leitura com IA ligada, entrega de e-mail de verdade (os convites foram lidos de uma pasta),
nota fiscal em XML e a revisão dos papéis de trabalho por uma segunda pessoa.
