# O que a nossa IA não faz: as provas de cada frase

> Uso interno. Conferido em 27/12/2026, já com as travas da consulta livre (branch `corrige-guarda-sql`
> incorporada). A página está em rascunho em `site/o-que-a-ia-nao-faz/index.html`. Nada foi publicado nem enviado.

As provas são de leitura do código e dos testes. "Limite" é o que a frase não cobre: serve para responder
se o dono do escritório perguntar. A separação entre escritórios/clientes (parte 3) foi testada de novo nesta
demanda, pelo programa de ataque; os demais testes citados não foram rodados aqui.

## 1. O que a IA não faz

| Frase da página | Prova | Limite |
|---|---|---|
| Não faz conta; o sistema calcula | `backend/src/ia/ferramentas.rs:287` (métricas), `:346` (calculadora); `backend/src/ia/fechamento.rs:290`; instrução em `backend/src/ia/prompt.rs:11` | A IA escolhe a conta que pede à calculadora e a consulta que faz. Conta certa sobre a pergunta errada é possível |
| Valor em R$ ou % é comparado; refaz uma vez; depois não aparece | `motor/src/verificador.rs:132`, `motor/src/regras_ia.rs` (`graves`, `revisar`), `backend/src/ia/agente.rs:477-505`. Testes `backend/tests/http.rs:500` e `:538`. No fechamento, entra o texto do sistema: `fechamento.rs:169`, teste `http.rs:625` | Vale também número que o usuário escreveu ou que já apareceu na conversa. Ver "não pega" na parte 4 |
| Só uma pessoa do escritório aprova | Único lugar que aprova: `fechamento.rs:390` (`definir_revisao`), chamado em `backend/src/api.rs:1016`. Nenhuma ferramenta da IA aprova: `agente.rs:41-126`. Cliente final barrado: `backend/src/acesso.rs:216-240` | O analista também aprova, não só o contador responsável |
| Até lá, a resposta da IA e o relatório saem como "prévia" | `regras_ia.rs` (`aviso_previa`), teste `http.rs:600`; Excel `dados/src/relatorio.rs:17`, teste `:595`; folha impressa `frontend/src/components/FolhaFechamento.tsx:9` | O aviso depende de o código reconhecer o mês. Não vale para outro assistente ligado por chave (falha 3) |
| Não muda os dados pela conversa: propõe e alguém aprova | `ferramentas.rs:193-220`, `backend/src/acoes.rs:290`. Teste `http.rs:363` | Vale para a conversa |
| Na planilha, sugere o grupo das contas: confira na prévia | `backend/src/ia/planilha.rs` (`classificar_contas`), prévia em `backend/src/importar.rs`, teste `backend/tests/importar.rs:404` | Cliente final com acesso também pode enviar e confirmar uma planilha da empresa dele (`acesso.rs:230-234`) |
| Não manda mensagem; alguém do escritório envia | A proposta aprovada vira rascunho: `acoes.rs:231`. O envio é outra ação: `dados/src/pedidos.rs:212`, só para rascunho | |
| O sistema manda até dois lembretes e o e-mail de mês pronto | Lembretes: `pedidos.rs:312` e `:715`, `backend/src/lib.rs:200`. E-mail: `api.rs:1023`, `dados/src/avisos.rs:32` | Só com o envio de e-mail e de WhatsApp configurado no servidor. Há também e-mails de conta e alertas aos sócios |

## 2. O que vai para a Anthropic

| Frase da página | Prova | Limite |
|---|---|---|
| Pergunta, conversa, nome e CNPJ da empresa | `agente.rs:130-150` e `:392-396` | Vão também regime e segmento. Pergunta direta sobre um número é respondida sem IA (`agente.rs:363`, teste `http.rs:252`) |
| Na conversa do escritório todo, o nome de todos os clientes | `agente.rs:151-163` | O pedido de rotina em português também leva a lista (`backend/src/rotinas.rs:223`) |
| Números, lançamentos, anotações; podem ter nome e CPF ou CNPJ | Resultado da consulta volta para a IA: `ferramentas.rs:254-285`, `agente.rs:470-474`. A tabela de contrapartes com documento é permitida: `backend/src/ia/guarda_sql.rs:23`, `prompt.rs:48`. Fechamento: `fechamento.rs:115-130` | Até 200 linhas por consulta. Nada é mascarado antes de sair |
| Amostra e descrições de planilha nova | `motor/src/planilha.rs:171`, `importar.rs` (`amostra(&arq, 45)`), `planilha.rs` (`mapear`, `classificar_contas`) | Cerca de 45 linhas por aba. Estrutura já conhecida não volta à IA |
| Com a IA desligada, nada é enviado e o cálculo continua | `backend/src/ia/mod.rs:157`, `agente.rs:369`, `fechamento.rs:307-316`; testes `http.rs:72`, `:252`, `:283` | Sem IA, a rotina se monta pelo formulário |
| Liga e desliga para o sistema todo | A IA é uma só no estado do servidor: `lib.rs:38` | Não há opção por escritório: possível pedido do piloto |
| Contrato proíbe treinar modelos | [Termos comerciais da Anthropic](https://www.anthropic.com/legal/commercial-terms), seção B, vigência 17/06/2025, aberto em 27/12/2026: "Anthropic may not train models on Customer Content from Services" | Vale para a conta comercial (API). Conferir a conta usada em produção e as exceções com o advogado |
| Guarda depende do modelo e do contrato | [Página de retenção da API](https://platform.claude.com/docs/en/manage-claude/api-and-data-retention), aberta em 27/12/2026: não guarda a conversa por padrão, com exceções e modelos que exigem 30 dias | O código pede `fallbacks` padrão (`agente.rs:406`): a resposta pode vir de outro modelo. Por isso a página não diz prazo |
| Outro assistente ligado à Ledvia recebe o que consultar | `backend/src/mcp.rs:104`; cliente final também cria chave: `acesso.rs:239` | Depende de alguém criar a chave |

## 3. Como os dados são protegidos

| Frase da página | Prova | Limite |
|---|---|---|
| Um escritório não vê o outro; o cliente final só vê a própria empresa | Nas rotas: `acesso.rs:276-287` (confere escritório e cliente), testes `backend/tests/acesso.rs:99` (`escritorios_nao_se_enxergam`) e `:141` (`papel_cliente_ve_so_a_propria_empresa`). Na consulta livre da IA: a guarda reescreve cada tabela com filtro por cliente (`guarda_sql.rs`, teste `executa_com_escopo_real`) **e** o banco nega tabela fora da lista (`dados/src/trava_leitura.rs`, teste `o_banco_nega_o_que_nao_esta_na_lista`); no `/mcp`, `backend/tests/acesso.rs:323` (`servidor_mcp_com_chave_pessoal`) | Vale para leitura de dados do cliente. A trava do banco é por tabela; o filtro por cliente é só da guarda |
| Senha não fica em texto | argon2id em `acesso.rs:56`, teste `senha_com_argon2` | |
| Chaves de Omie, Conta Azul e Bling cifradas | `dados/src/cofre.rs:63`, `dados/src/pipeline.rs:150`, teste `fonte_api_exige_campos_e_cifra_config` | Só as chaves (e o segredo das duas etapas). Lançamentos, notas e nomes **não** são cifrados pelo programa: depende da hospedagem. A chave do cofre precisa ficar fora do banco |
| Duas etapas, exigível dos sócios, bloqueio de 15 min | `acesso.rs:28-29`, `:265`, `:402-438`; testes `backend/tests/contas.rs:72`, `acesso.rs:207` (em `backend/tests`) | A exigência vem ligada na imagem de produção (`Dockerfile:58`), desligada fora dela |
| Registro de quem fez cada ação e quando | `acesso.rs:290-324`, `:588`; testes em `backend/tests/acesso.rs:141` e `:222` | Leitura comum, login e resposta pelo link sem senha não entram. A tela mostra as últimas 500. Se a gravação falhar, a ação segue (só vai ao registro técnico) |
| Exportar | `dados/src/lgpd.rs:13` e `:57`; só sócio: `acesso.rs:207`; teste `backend/tests/acesso.rs:222` | Não sai tudo (falha 2) |
| Excluir a empresa e esses dados | `lgpd.rs:93-129`, teste `exporta_sem_segredos_e_exclui_tudo`; só sócio: `acesso.rs:215` | Fica o nome em lotes e preparos, e a conversa do escritório todo (falha 2). Cópias de segurança, quando houver, guardam até o rodízio |

## 4. O que ainda não temos e o que a conferência não pega

- Sem selo, sem teste de segurança externo e sem escritório real: nenhum registro no repositório. O fundador confirma.
- Regras por validar: `docs/piloto/regras-para-validar.md`.
- O que escapa: `avaliacao/respostas_ia.json`, casos `escapa_*` (número certo no lugar errado, número por extenso,
  quantidade sem unidade, regra fiscal sem citar a lei, regra errada com fonte certa).

## 5. O que ficou de fora da página

| Afirmação | Por quê |
|---|---|
| "A IA não vê senhas nem chaves" | Agora é verdade (a guarda e a trava do banco negam `usuarios` e `fontes.config_cifrada`); fora da página só para não encher a mensagem. Pode entrar se o fundador quiser |
| Conexão protegida, cópia de segurança, local dos dados, disponibilidade | Dependem da hospedagem, e o sistema não está no ar |
| "Tudo fica registrado", "exporta tudo", "apaga tudo" | Não é verdade por inteiro (parte 3) |
| Prazo de guarda na Anthropic | Depende do modelo e da conta. O artigo `privacy.anthropic.com` não abriu deste ambiente |
| Comparação com empresas de outros escritórios | Só totais, com adesão e grupo mínimo de 5 (`dados/src/benchmark.rs:84`, `motor/src/benchmark.rs:21`). Dizer na conversa, se o escritório for aderir |

## Falhas de separação: corrigidas e travadas (conferidas nesta demanda)

**1. (Era crítica) A consulta livre lia dados de outro escritório por CTE com nome de tabela.** A guarda juntava os nomes de
todas as CTEs (`WITH`) e os liberava sem filtro. **Corrigida:** cada CTE é renomeada com um prefixo que nenhuma tabela tem, então
`WITH usuarios AS (...)` não alcança a tabela `usuarios`. Teste que tranca: `backend/tests/acesso.rs:323`
(`servidor_mcp_com_chave_pessoal`, laço por `usuarios`, `registros_brutos`, `tokens_api`, `clientes`) e
`backend/src/ia/guarda_sql.rs` (`cte_com_nome_de_tabela_nao_fura_o_escopo`).

**1b. (Era alta) `x IN tabela` citava uma tabela onde o filtro por cliente não chegava** — oráculo para confirmar e-mail/linha de
outro escritório. **Corrigida em dois lugares:** a guarda recusa qualquer tabela citada fora do `FROM` (`guarda_sql.rs`, `Inspetor.fora_do_from`;
testes `rejeita("SELECT 1 IN clientes")` e afins em `guarda_sql.rs:321`), e o próprio SQLite nega tabela fora da lista nas conexões de
leitura (`dados/src/trava_leitura.rs`, teste `o_banco_nega_o_que_nao_esta_na_lista`).

Reteste desta demanda (programa de ataque com a guarda real + `dados::conectar_leitura` real, dois escritórios no banco, escopo do
cliente 1): **159 consultas** (ler outro cliente nas tabelas permitidas; `IN tabela`/tupla; subconsulta correlacionada; USING/NATURAL
JOIN; apelido igual a nome de tabela; maiúsculas, acentos, aspas, `--`/`/*` dentro de texto, barra invertida, caractere nulo; CTE com
lista de colunas; `usuarios`/`fontes.config_cifrada`/`sqlite_master`). **Nenhuma vazou** dado de outro cliente/escritório: cada tentativa
voltou vazia (filtrada) ou foi recusada pela guarda ou pelo banco.

## Falhas que seguem para o quadro (P21)

**2. Média: exportar e excluir não cobrem tudo.** `docs/lgpd/README.md` diz "todas as tabelas do cliente". Faltam na lista de
`lgpd.rs:13`, entre outras: `ajustes_contabeis`, `papeis_trabalho`, `checklist_itens`, `acoes_propostas`, `duplicidades`,
`oportunidades_decisoes` e os arquivos originais. Na exclusão, ficam as conversas sem cliente (`conversas.cliente_id` nulo), o nome da
empresa em `lotes_fechamento.detalhes` (`ia/fila.rs:92`) e `preparos.resultado`. Para repetir: perguntar algo da empresa na conversa
do escritório todo, excluir a empresa e consultar `conversas`.

**3. Baixa: mês aberto sem "prévia" no assistente externo.** `mcp.rs:177` devolve as métricas sem dizer se o mês foi aprovado, contra
a regra "prévia em toda tela e em todo arquivo". Para repetir: chamar `calcular_fechamento` por `/mcp` num mês em rascunho.

**4. Baixa: documento promete mais que o código.** `docs/lgpd/README.md` diz "toda ação autenticada fica registrada"; leituras não
ficam (`acesso.rs:291-292`). O DPA não cita o WhatsApp (Meta) como suboperador, e o código envia mensagens por ele.

## Antes de enviar

- [ ] Fundador: confirmar "O que ainda não temos", o contato e a conta comercial da Anthropic.
- [ ] Advogado: envio de dados à Anthropic (empresa dos Estados Unidos), base legal, exportação e exclusão.
- [ ] Quando houver hospedagem: escrever local dos dados, cópia de segurança e conexão, com prova.
