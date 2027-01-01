# Contrato da API — v1

Back-end Rust (axum) em `http://localhost:8080`. Front-end Vite em `http://localhost:5173`
com proxy `/api` → `:8080`. Todo JSON em UTF-8; datas `AAAA-MM-DD`; competência `AAAA-MM`;
valores monetários em número (reais, 2 casas). Percentuais (`margem`, `variacao_pct`,
`participacao`) são **frações** (0.12 = 12%); `variacao_pct` é `null` quando o mês anterior é zero. Erros: HTTP 4xx/5xx com `{"erro": "mensagem"}`.

## Acesso (v1)
Toda rota de `/api/` exige `Authorization: Bearer <token>`, exceto `GET /api/saude`, `GET /api/formulas`,
`POST /api/login`, `POST /api/configuracao-inicial`, `POST /api/cadastro` e as rotas de senha (`/api/senha/*`). Sem token ou com sessão vencida: **401**. Papel sem
permissão: **403** (registrado na auditoria). Cliente de outro escritório: **404** (mesma resposta de um id
inexistente, para não revelar o que existe).

| Papel | Pode |
|---|---|
| `socio` | tudo, inclusive equipe, auditoria, operação, exportar e excluir cliente |
| `analista` | tudo da operação do escritório, menos equipe, auditoria, operação, exportar e excluir |
| `cliente` | só a própria empresa: painel, FP&A, saúde das fontes, ingestões, fontes, fechamentos **revisados**, orçamento (editar e importar), enviar arquivos, chat, recibo/ponte/Simples/Presumido/simulação, resultado por dia, pedidos de pendência (ler e responder), segundo fator |

- `POST /api/configuracao-inicial` `{escritorio, nome, email, senha}` → `Sessao` (só quando não há usuário; depois 409)
- `POST /api/login` `{email, senha, codigo?}` → `Sessao`. 401 se não confere; **429** após 5 falhas (15 min).
  Com segundo fator ativo e sem `codigo`: 401 `{segundo_fator: true}` (não conta como falha). `codigo` aceita o do
  aplicativo ou um código de recuperação
- `POST /api/logout` → 204 · `GET /api/eu` → `Usuario`
- `GET /api/usuarios` (sócio) → equipe · `POST /api/usuarios` `{nome, email, senha, papel, cliente_id?}` → 201 ·
  `PATCH /api/usuarios/:id` `{ativo}` (desativar derruba as sessões)
- `GET /api/auditoria` (sócio) → últimas 500 ações `{usuario_email, metodo, caminho, cliente_id, status, detalhe, em}`.
  `detalhe` = o que mudou, de → para (hoje, na edição do cliente); `null` nas outras ações. Excluir o cliente apaga o detalhe
- `GET /api/clientes/:id/exportar` (sócio, LGPD) → `application/zip`: `dados/<tabela>.json`, `arquivos/` (originais), `anexos/`
  (comprovantes) e `LEIA-ME.txt` (o que não saiu e por quê), sem segredos. O destino de cada tabela está em `dados/src/lgpd/inventario.rs`
- `GET /api/clientes/:id/exclusao` (sócio) → `{arquivos_com_outras_empresas: [{id, nome, outras: [nome]}]}`: originais que a
  exclusão apaga e que também alimentam outra empresa
- `DELETE /api/clientes/:id` (sócio, LGPD) → 204; apaga a empresa, os arquivos dela e o que o escritório guardava sobre ela
  (`docs/lgpd/retencao.md`). 409 se há importação dela em andamento

`Sessao = {token, usuario: Usuario}` (vale 12 h) ·
`Usuario = {id, escritorio_id, escritorio, nome, email, papel: "socio"|"analista"|"cliente", cliente_id}`

## Saúde e operação
- `GET /api/saude` → `{"ok": true, "acesso_configurado": bool, "ia_configurada": bool, "modelo": "claude-opus-5-5"}`
- `GET /api/operacao?conferir=1` (sócio) → `{valor: {fechamentos_revisados, aprovados_sem_edicao,
  pct_aprovados_sem_edicao, horas_poupadas_estimadas, premissa_horas, ia_30d: {chamadas, fechamentos_com_ia,
  correcoes_do_verificador, tokens_entrada, tokens_saida, custo_estimado_usd}}, emails_sistema: {status: n}, versao, no_ar_ha_s, ia_configurada, clientes, lancamentos,
  fontes: {total, com_erro, agendadas}, ingestoes_24h: {sucesso, erro}, fechamentos: {revisados, rascunhos},
  avisos_pendentes, sessoes_ativas, agregado: {divergencias, ms} | null, backup: {replica_externa, destino, arquivos:
  {destino, fora_do_servidor}}, retencao_bruto: {anos, ultima: {executada_em, anos, corte, removidos, ms} | null}}`. Com `conferir=1`, compara o agregado
  mensal com a soma direta dos lançamentos (deve dar 0 divergências).

- `GET /api/ia/registro?origem=&referencia=&limite=100` (usuários do escritório) → `{chamadas: [{id, criado_em,
  origem, modelo, cliente_id, cliente, referencia, duracao_ms, parada, ferramentas: [nome], tokens_entrada,
  tokens_saida, tokens_cache_lido, custo_usd, erro, regras: [nome da regra quebrada]}], resumo_30d: [{origem, chamadas, erros, p50_ms, p95_ms,
  tokens_entrada, tokens_saida, taxa_cache, custo_usd}], regras: [{id, nome, texto, acao: "refazer"|"avisar",
  falhas_30d}]}`. Regra quebrada não conta como erro; fica gravada em `uso_ia.erro` só com o nome
  (`regra_ia:numero_com_origem`), sem o texto. Cada chamada ao modelo é registrada, inclusive as que
  falham. `origem` ∈ chat, fechamento, fechamento_correcao, leitura_planilha, classificacao_planilha,
  correcao_planilha, preparar_mes, rotina; `referencia` liga a chamada ao que ela serviu (`conversa:12`,
  `fechamento:2026-11`, `importacao:7`). O custo é estimado pelo preço de lista.

## Fórmulas (a IA não calcula)
`GET /api/formulas` (público) → `[{id, grupo, nome, formula, detalhes, codigo}]`. `codigo` aponta a função
que faz a conta (`"dados/src/fpa.rs::projetar"`). `regras` são os números das regras de
`docs/regras/regras.json` que a conta usa.

`GET /api/regras` (com login, inclusive o cliente final) → `{hoje, regras: [{numero, titulo, tipo, situacao,
vale_ate, fontes: [{nome, url, tipo}]}], formulas: {id: [números]}, por_resultado: {número: "casos"}}`.
`por_resultado` = regras que só mudam para alguns casos; o DAS (`/simples`) diz em `regras_afetadas: [números]` se o
resultado está num deles. Regra do selo em `docs/regras/README.md`. O arquivo entra no binário
(`motor::regras`), então servidor e navegador (WebAssembly) leem o mesmo. `hoje` é o dia do servidor: a tela
compara com `vale_ate` e avisa ao lado do valor.

## Carteira do escritório
`GET /api/carteira` (escritório) → clientes visíveis, da maior prioridade para a menor:
`[{cliente_id, nome, competencia, receita, resultado, margem, a_receber_vencido, a_pagar_vencido,
fechamento: "revisado"|"rascunho"|null, fontes_com_problema, sinais: [{tom: "critico"|"atencao", texto}], prioridade}]`.
Prioridade = 3 × críticos + 1 × atenção (regras em `dados/src/carteira.rs::sinais`).

**Avisos do mês em curso** (escritório; o papel cliente recebe 403). Regras em `motor/src/avisos.rs`. Nada é gravado nem enviado.
- `GET /api/clientes/:id/avisos-do-mes` → `{competencia, ate: "AAAA-MM-DD"|null, avisos: [{tipo: "conta_faltou"|"receita_faltou"|
  "fora_do_padrao"|"venda_sem_nota"|"nota_sem_venda", titulo, detalhe, centavos, conta: [passo], link, acao}], sem_avaliar: [motivo]}`.
  Sempre o mês de hoje. Do maior valor para o menor; **não some os avisos**: dois podem falar do mesmo dinheiro. A tela põe
  `?competencia=` no `link`. `ate` null = nada do mês chegou. `sem_avaliar` diz por que algo não foi avaliado (falta histórico, por exemplo).
- `GET /api/avisos-do-mes` → `[{cliente_id, competencia, ate, qtd, maior: {titulo, centavos}|null}]`, dos clientes visíveis. À parte
  de `/api/carteira`, que não espera por ela.

**Migração da carteira (L9)** (escritório; o papel cliente recebe 403). Leitura e gravação em `dados/src/importar_carteira.rs`; sem IA.
O arquivo (xlsx, xls, ods, csv) não é guardado: a tela manda o mesmo arquivo a cada ajuste da prévia e na gravação. Limite de 10 MB e 20 mil linhas.
- `POST /api/carteira/importar/previa` (multipart `arquivo` e, opcional, `pedido` = JSON `{mapeamento?: {colunas: {campo: índice}, regimes:
  {nome normalizado: "simples_nacional"|"lucro_presumido"|"lucro_real"|"mei"|""}}, existentes: "pular"|"atualizar"}`) → `{arquivo, aba,
  linha_cabecalho, impressao, lembrada: {exemplo, usos}|null, colunas: [{indice, titulo, campo|null, exemplos}], campos: [{campo, rotulo}], mapeamento,
  regimes: [{valor, chave, linhas, regime|null, origem: "lido"|"escolhido"|"desconhecido"}], existentes, totais: {linhas, novos, atualizar, iguais,
  pular, erros, ignoradas}, pendencias: [{item, clientes}], avisos, linhas: [{linha, acao: "novo"|"atualizar"|"igual"|"pular"|"erro"|"ignorar",
  nome, documento, regime, cliente_id, mudancas, erros, avisos, falta}]}`. Nada é gravado. Sem `mapeamento`: o lembrado para o mesmo
  cabeçalho, ou o dos títulos (sinônimos). `regimes[...] = ""` = entra sem regime (vira pendência). Campo vazio no arquivo nunca apaga.
- `POST /api/carteira/importar` (o mesmo envio e `esperado` = JSON `{novos, atualizar}` da prévia) → 201 `{importacao_id, criados, atualizados,
  mantidos, erros, ignoradas, pendencias: [{cliente_id, nome, documento, falta}]}`. Uma transação; 409 se a carteira mudou desde a prévia;
  lembra o mapeamento para o próximo arquivo com o mesmo cabeçalho.
- `GET /api/carteira/importacoes` → as 20 últimas `[{id, arquivo, criados, atualizados, criada_em, desfeita_em, por}]`.
- `POST /api/carteira/importacoes/:id/desfazer` → `{importacao_id, apagados, restaurados, mantidos: [{cliente_id, nome, motivo}]}`. Cliente criado
  que já tem trabalho (fonte, fechamento, guia, acesso…) fica; campo atualizado que alguém mudou depois fica. Só uma vez.
- `GET /api/carteira/cadastro-pendente` → `[{cliente_id, nome, documento, falta: ["CNPJ"|"regime"|"anexo do Simples"|"atividade do MEI"|
  "data de abertura"|"CNAE"]}]` (o "fator R" só a prévia sabe dizer, porque o banco não guarda se foi informado).

## Clientes (empresas atendidas pelo escritório)
- `GET /api/clientes` → `[Cliente]`
- `POST /api/clientes` `{nome, cnpj?, regime_tributario?, segmento?}` → `Cliente`. 400: nome vazio, regime fora de
  `simples_nacional | lucro_presumido | lucro_real | mei` ou CNPJ sem número nenhum. O CNPJ é gravado sem pontuação e
  pode ter letras; dígito verificador errado e CNPJ repetido são avisos da tela, não recusa
- `PATCH /api/clientes/:id` `{nome?, cnpj?, regime_tributario?, segmento?, confirmar?}` (sócio e analista) → `Cliente`.
  Mesma validação da criação. Campo ausente não muda; texto vazio apaga (menos o nome). Trocar o CNPJ relê as notas em
  XML já recebidas, na mesma transação. Se a troca muda alguma nota ou alcança mês aprovado e não veio
  `confirmar: true`, nada é gravado: **409** `{erro, efeito: {muda_regime, meses_aprovados: ["AAAA-MM"], notas: {lidas,
  mudam, de_outras_antes, de_outras_depois, vendas_antes_centavos, vendas_depois_centavos, meses} | null}}`. O
  fechamento aprovado guarda os próprios números e não muda; o rascunho afetado fica `desatualizado`. O que mudou vai
  para a auditoria em `detalhe`. 400 se há notas sendo lidas naquele momento
- `POST /api/demo` → cria clientes de demonstração com 12 meses de dados ingeridos
  pelo pipeline real (planilha + extrato OFX + XML de NF-e) → `{"clientes": [Cliente]}`. Idempotente.

`Cliente = {id, nome, cnpj, regime_tributario, segmento}`

## Painel
`GET /api/clientes/:id/resumo?competencia=AAAA-MM` (padrão: último mês **fechado** com dados) →
```json
{
  "competencia": "2026-11",
  "receita": 0, "despesa": 0, "resultado": 0, "margem": 0.0,
  "caixa_entradas": 0, "caixa_saidas": 0,
  "a_receber_vencido": 0, "a_pagar_vencido": 0,
  "serie": [{"competencia": "2026-01", "receita": 0, "despesa": 0, "resultado": 0}],
  "qualidade": {"sem_categoria": 0, "movimentos_nao_conciliados": 0}
}
```

## Fontes de dados (camada de dados genérica)
- `GET /api/fontes/catalogo` → `[Plugin]`
  `Plugin = {tipo, nome, descricao, modo: "api"|"arquivo", campos_config: [{nome, rotulo, segredo: bool}], extensoes: [".csv", ...]}`
  Tipos v0: `planilha`, `ofx`, `nfe_xml` (arquivo); `omie`, `conta_azul`, `bling` (api).
- `GET /api/clientes/:id/fontes` → `[Fonte]` — `Fonte = {id, tipo, nome, status, ultima_ingestao,
  agendamento: "manual"|"horaria"|"diaria", proxima_execucao, ultimo_erro}`
- `PUT /api/fontes/:id/agendamento` `{agendamento}` → `Fonte`. Só fontes de API (400 para arquivo ou valor inválido).
  O agendador busca os últimos 35 dias; após falha, espera 1 h, 2 h, 4 h… até 24 h.
- `GET /api/clientes/:id/saude-fontes` → `[{fonte_id, nome, tipo, estado: "em_dia"|"desatualizada"|"com_erro"|"sem_dados",
  mensagem, ultima_ingestao, agendamento}]`
- `POST /api/clientes/:id/fontes` `{tipo, nome, config: {...}}` → `Fonte` (config é cifrada; nunca retorna)
- `POST /api/fontes/:id/sincronizar` `{de?, ate?}` → `Ingestao` (fontes do modo api)
- `POST /api/clientes/:id/arquivos` multipart (`arquivo`, opcional `tipo`; sem tipo, detecta pela extensão:
  .csv/.xlsx → planilha, .ofx → ofx, .xml → nfe_xml). Cria a fonte do arquivo se não existir → `Ingestao`
- `POST /api/importar` multipart (`arquivo`; opcional `cliente_id`; `fechamento=nao` para pular o fechamento) →
  `{arquivo, arquivo_id, leitura_id, leitura_por: "ia"|"regras"|"memoria", classificacao_por, etapas: [{etapa, por: "ia"|"regras"|"memoria"|"motor"|"aviso", detalhe}],
  observacoes: [str], mapeamento, descartes: [{local, motivo, conteudo}], empresas: [{cliente_id, nome, cliente_novo,
  conferencia: {linhas, soma_lida, soma_no_livro, entradas, saidas, confere}, ingestao: Ingestao, fechamento, duplicidades}], ignoradas}`.
  Planilha de QUALQUER formato (todas as abas, várias empresas): a IA do servidor devolve o mapeamento e a
  classificação das contas (não calcula); o motor aplica a todas as linhas, confere a soma ao centavo e grava
  pela fonte `planilha_lida` (camada bruta com a célula de origem → padronizada). Cada empresa vira cliente do
  escritório (ou atualiza o de mesmo nome; com `cliente_id` e uma empresa só, vai para ele). Reenviar o mesmo
  arquivo não duplica: o id de cada linha vem do conteúdo (data, tipo, valor, descrição, conta, contraparte), a fonte é a
  ESTRUTURA do arquivo (impressão dos cabeçalhos, não o nome) e cada envio substitui os meses que traz — linha apagada
  ou alterada na planilha sai da base (`padronizados.removidos`; a camada bruta guarda o histórico). Sem IA configurada,
  as regras leem e classificam. Acesso de cliente: sempre a própria empresa. `empresas[].duplicidades` = pares
  suspeitos com outras fontes.
- Prévia e confirmação (o que a tela usa): ler e gravar são duas fases; nada entra na base antes do "Gravar".
  Leitura e gravação rodam em SEGUNDO PLANO no servidor (até 2 importações ao mesmo tempo por servidor; as
  outras esperam a vez): as rotas devolvem 202 na hora e a tela acompanha por `GET /api/importacoes/:id`. O estado
  fica no banco. Cada execução arrenda o registro por 60 s e renova enquanto trabalha. Se o servidor cair, outro
  servidor (ou o mesmo, ao voltar) retoma a fase a partir do arquivo guardado, numa varredura a cada 30 s (até 3
  tentativas; gravar de novo é seguro porque cada linha é identificada pelo conteúdo). Prévias paradas há
  mais de 7 dias são descartadas e o conteúdo apagado.
  - `POST /api/importar/previa` multipart (`arquivo`; opcional `cliente_id`) → 202 `Registro` (estado `lendo`) =
    `{id, nome, estado: "lendo"|"revisao"|"gravando"|"concluida"|"erro"|"descartada", cliente_id, etapas, previa,
    resultado, erro, criada_em, atualizada_em}`. `previa` = `{arquivo, arquivo_id, leitura_por, classificacao_por,
    observacoes, descartes, empresas: [{nome, lancamentos, entradas, saidas, confere, de, ate, sugestao,
    destino: {cliente_id, nome}|null}], contas: [{chave, rotulo, exemplos, qtd, total, tipo, categoria, grupo,
    origem: "contador"|"memoria"|"ia"|"regras"}]}`. `destino` null = cliente novo.
  - `GET /api/importacoes/:id` → `Registro` (as etapas são gravadas enquanto acontecem).
  - `GET /api/importacoes` → as 20 mais recentes `[{id, nome, estado, cliente_id, erro, criada_em, atualizada_em}]`
    (a tela usa para retomar a importação em andamento depois de recarregar).
  - `POST /api/importacoes/:id/confirmar` `{empresas: [{nome, cliente_id? | novo_nome? | ignorar?}],
    contas: [{chave, grupo, categoria?}], fechamento: bool}` → 202 `Registro` em `gravando`; ao terminar,
    `concluida` com `resultado: Importacao` (se falhar, volta a `revisao` com `erro`). Só em `revisao` (senão 409). Empresa sem escolha segue o `destino` da prévia. Conta ajustada vira decisão do contador
    para os próximos envios (o grupo manda no tipo). Grupo inválido → 400 e a importação continua em revisão. A
    gravação relê o arquivo guardado com o mesmo mapeamento: o que foi revisado é o que entra.
  - `POST /api/importacoes/:id/descartar` → 204.
  - `POST /api/importacoes/:id/responder` `{respostas: [{duvida, opcao}]}` → 202 em `lendo`. Aplica as respostas às
    `previa.duvidas` (campo trocado e validado pelo motor), memoriza a leitura como confirmada pelo contador e relê o
    arquivo guardado, sem chamar a IA para a estrutura. 400 se a resposta deixa a leitura sem lançamentos; 409 fora da revisão.
  - Autocorreção: depois de aplicar o mapeamento da IA, o motor diagnostica a leitura (`motor::planilha::diagnosticar`:
    tabela sem lançamentos, linhas com data e valor descartadas por "sem data"/"sem valor", descarte demais numa aba).
    Havendo sinal, a IA recebe o diagnóstico e devolve outro mapeamento (até 2 rodadas, origem `correcao_planilha`);
    só fica a correção que melhora o diagnóstico. O que sobrar vai em `previa.suspeitas`; perguntas da IA em
    `previa.duvidas` `[{pergunta, aba, campo, opcoes: [{rotulo, valor}]}]` (a primeira opção é a usada).
  - `POST /api/importar` continua fazendo as duas fases de uma vez, aceitando a prévia (para integrações).
- Memória da leitura (por escritório): a 1ª vez que uma ESTRUTURA de planilha chega, a leitura (mapeamento) e a
  classificação das contas ficam guardadas; o mesmo relatório no mês seguinte é lido pelo motor direto, sem chamar a
  IA (`leitura_por: "memoria"`). Só as contas novas vão à IA. Reclassificar uma conta no plano de contas
  (`PUT .../plano-contas/:categoria`) vale para os próximos envios do escritório (origem `contador`, prevalece sobre a IA).
  - `GET /api/leituras` → `[{id, impressao, origem: "ia"|"regras"|"contador", exemplo, usos, criada_em, usada_em, mapeamento}]`
  - `DELETE /api/leituras/:id` → 204 (o próximo envio dessa estrutura volta a ser lido pela IA)
- Arquivo original: todo envio a `/api/importar` é guardado como chegou (`importacao.arquivo_id`; o mesmo conteúdo
  uma vez só). Cada linha bruta aponta para o arquivo e para a leitura usada. Excluir o cliente (LGPD) apaga os
  arquivos que só alimentavam ele.
  - `GET /api/clientes/:id/arquivos` → `[{id, nome, tamanho, enviado_por, enviado_em}]`
  - `POST /api/arquivos-enviados/:id/reler` → `Importacao` (relê com a leitura e a classificação atuais)
- `GET /api/clientes/:id/duplicidades` → `{pares: [{tipo, a: Lado, b: Lado, sugerido_ignorar}], decisoes: [...],
  dias_de_tolerancia}` — mesmo tipo, mesmo valor ao centavo, datas a até 3 dias, fontes diferentes, sem decisão.
  `Lado = {id, fonte, fonte_tipo, data, descricao, categoria, contraparte, valor, status}`
- `POST /api/clientes/:id/duplicidades` `{ignorar, manter}` (o ignorado sai dos cálculos, como cancelado, e continua
  assim nas próximas ingestões) ou `{manter_ambos: [a, b]}` (não é duplicado) → 204
- `DELETE /api/clientes/:id/duplicidades/:decisao` → 204 (desfaz; o ignorado volta ao status anterior)
- `GET /api/saude-dados` → `{clientes: [{cliente_id, nome, estado: ok|atencao|critico, conferido_em,
  problemas: [{origem: fonte|conferencia|exclusoes, gravidade: critico|atencao|info, titulo, detalhe, centavos}]}],
  resumo: {clientes, ok, atencao, critico}, backup: {replica_externa, destino, arquivos: {destino,
  fora_do_servidor}}, conferindo}` — escritório
  (não o acesso de cliente). Só lê o que já foi calculado: saúde das fontes, a última conferência e as exclusões
  suspensas. Sem total em R$, porque dois problemas podem falar do mesmo dinheiro; ordem: estado e, dentro dele, o problema de maior
  valor. Cliente nunca conferido é conferido em segundo plano (`conferindo: true`).
- `GET /api/clientes/:id/conferencia` → `{calculado_em, achados: [Achado]}` — a última conferência de qualidade
  (roda depois de cada leitura; calcula na hora se nunca rodou). `POST` confere de novo e devolve o mesmo formato.
  `Achado = {regra, gravidade: alta|media|info, titulo, mensagem, centavos, conta: [passo], acao}`. Regras:
  `extrato_nao_fecha` (saldo do banco no OFX × saldo inicial + movimentos; sem saldo inicial,
  `acao = {tipo: "saldo_inicial", conta_bancaria_id, valor}`), `datas_absurdas`, `valor_fora_do_padrao`
  (mais de 10× a mediana da conta em 12 meses e mais do dobro do maior valor), `mes_incompleto` (menos de 40% da
  mediana de lançamentos da fonte), `totais_divergentes` (agregado mensal × soma direta, últimos 12 meses).
- `PUT /api/clientes/:id/contas-bancarias/:conta/saldo-inicial` `{valor, data?}` → `Conferencia` (sem data: véspera
  do primeiro movimento da conta). Reimportar o extrato não zera o saldo inicial informado.
- `GET /api/clientes/:id/exclusoes-origem` → `{itens: [Exclusao], freio: {fracao, minimo}}` — lançamentos que
  sumiram de uma janela que a fonte declarou completa (contas a receber e a pagar por vencimento no Conta Azul e no
  Bling). `Exclusao = {id, fonte_id, fonte, ingestao_id, lancamento_id, descricao, tipo, data_vencimento, valor,
  status_anterior, situacao: cancelada|suspensa|voltou|desfeita, criado_em}`. Até o freio (30% dos lançamentos da
  janela e no mínimo 5), o ausente sai das contas (status cancelado); acima, nada muda e a exclusão fica `suspensa`.
- `POST /api/clientes/:id/exclusoes-origem/aplicar` `{ingestao_id}` → `{aplicadas}` (as suspensas daquela leitura
  saem das contas)
- `DELETE /api/clientes/:id/exclusoes-origem/:exclusao` → 204 (não foi excluído: volta ao status anterior e não
  é cancelado de novo)
- `POST /api/fontes/:id/reprocessar` → `Ingestao` — refaz a camada padronizada a partir da última versão
  de cada registro bruto, sem chamar a fonte (útil quando um mapeamento muda)
- `POST /api/fontes/:id/aceitar-contrato` → `Ingestao` — a API do ERP mudou e a mudança é esperada: a
  referência do contrato do conector recomeça e a fonte é reprocessada da camada bruta (escritório; cliente não)
- `GET /api/clientes/:id/ingestoes` → `[Ingestao]`

`Ingestao = {id, fonte_id, fonte_nome, fonte_tipo, status: "executando"|"sucesso"|"erro", descricao,
brutos_novos, brutos_iguais, padronizados: {"lancamentos": 10, ...}, avisos: [str], erro, iniciada_em}`

## Assistente (agente com ferramentas) — SSE
`POST /api/chat` `{"cliente_id": number|null, "mensagens": [{"role": "user"|"assistant", "content": "..."}]}`
Resposta `text/event-stream`. Eventos:
- `event: passo` `data: {"ferramenta": "consultar_sql", "entrada": {...}, "resumo": "12 linhas",
  "sql": "SELECT ...", "colunas": ["..."], "linhas": [[...]]}` — a cada ferramenta que o agente usa
  (`sql`, `colunas`, `linhas` só em consultas; no máximo 50 linhas)
- `event: verificacao` `data: {"total": 5, "verificados": 5, "nao_verificados": [], "regras"?: [{regra, nome,
  detalhe}], "segurada"?: true}` — conferência da resposta com as regras abaixo. A que quebra uma regra "refaz"
  volta uma vez para a IA (passo `conferir_resposta`); se quebrar de novo vem `segurada: true` e o texto da IA
  não é enviado: responde o motor, quando ele sabe a pergunta, ou um aviso que diz qual regra quebrou
- `event: parcial` `data: {"texto": "trecho"}` — o texto da IA chegando enquanto é escrito. É rascunho: um `passo`
  novo (ferramenta ou correção) o descarta, e a `resposta` o substitui. Sai por frase inteira, já conferida: a
  frase que quebra uma regra não aparece e o rascunho para ali
- `event: resposta` `data: {"texto": "markdown em português", "origem"?: "motor", "ms"?: number}`
- `event: erro` `data: {"mensagem": "..."}`
- `event: fim` `data: {}`

### Regras de comportamento da IA
Texto e código no mesmo lugar: `motor/src/regras_ia.rs` (o prompt lê o texto dali). Valem para o assistente, para o
texto do fechamento e para a versão no navegador. No fechamento, qualquer quebra repetida dá lugar ao texto do motor.

| Regra | O que o código confere | Se quebrar no assistente |
|---|---|---|
| Número com origem | R$, % e número formatado veio de ferramenta, da pergunta ou de resposta já conferida | refaz |
| Regra fiscal com fonte | lei, artigo ou norma citada veio do sistema ou da pergunta | aparece com aviso |
| Mês aberto é prévia | não chama de aprovado o mês sem aprovação | refaz; o rótulo "Prévia" é escrito pelo código |
| Não diz que fez | "aprovei", "enviei", "lancei"... e proposta tratada como executada | refaz |
| Só o cliente aberto | não dá número com o nome de outro cliente | refaz |
| Avisa quando falta dado | consulta vazia precisa ser dita | aparece com aviso |

O código procura palavras e números, não entende o assunto: não vê número certo no lugar errado, número por extenso
nem regra fiscal errada dita sem citar a lei. Os casos conhecidos estão em `avaliacao/respostas_ia.json` (`escapa`).

Ferramentas do agente: `consultar_sql` (só leitura, limitado aos clientes
que o usuário enxerga), `calcular_fechamento`, `analisar_fpa`, `verificar_qualidade`, `listar_fontes` e `calcular` — a calculadora do motor
(`{"contas": [{"rotulo", "expressao"}]}`, com `soma`, `media`, `min`, `max`, `abs`, `arred`, `variacao`,
`participacao`). Um usuário `cliente` conversa sempre sobre a própria empresa.

**Resposta direta do motor (sem IA):** com um cliente selecionado, pergunta que pede UM indicador de UM mês (receita,
despesa, resultado, margem, caixa, vencido a receber/pagar, maiores despesas; mês por nome, `AAAA-MM`, `MM/AAAA` ou
"mês passado") é respondida por `motor::respostas` em milissegundos: `passo` com `ferramenta: "resposta_direta"`,
`verificacao` e `resposta` com `origem: "motor"`. Pedido de causa, comparação, período, simulação ou conselho segue
para a IA. Funciona também sem IA configurada e no modo navegador (WebAssembly, operação `responder`).

**"Por que mudou?" sem IA:** sem IA configurada, "por que o resultado/lucro/receita mudou (caiu, subiu)…" é respondida
pelo motor com as causas da variação (`passo` com `ferramenta: "explicar_variacao"`, `resposta` com `origem: "motor"`).
Com IA, a IA chama a ferramenta `explicar_variacao` e redige a explicação sobre as causas calculadas.

Sem `ANTHROPIC_API_KEY`/credencial: perguntas diretas são respondidas pelo motor; as demais recebem `event: erro`
explicando como configurar.

## Propostas de ação da IA (aprovação do contador)
A IA nunca altera a base. No assistente (usuários do escritório), ela tem quatro ferramentas que só **propõem**:
`propor_reclassificacao`, `propor_pedido_ao_cliente`, `propor_ignorar_duplicidade`, `propor_gerar_fechamento`.
O código valida os parâmetros contra a base, monta o resumo e grava a proposta pendente; o evento `passo` traz `proposta`.
- `GET /api/acoes?estado=pendente&cliente_id=` → `[{id, cliente_id, cliente, tipo, parametros, resumo, motivo, origem
  (chat | preparar_mes | rotina | agente_fechamento | escritorio), referencia, estado (pendente | executando | aprovada | recusada | falhou), criada_por,
  decidida_por, decidida_em, resultado, erro, criada_em}]` (clientes visíveis ao usuário; acesso de cliente não tem).
- `POST /api/acoes/:id/aprovar` → revalida (a base pode ter mudado) e executa pelas mesmas funções das telas
  (plano de contas, duplicidades, pedidos em rascunho, fechamento). Devolve a proposta `aprovada` ou `falhou` com o erro.
  Duas aprovações: a segunda recebe 409.
- `POST /api/acoes/:id/recusar` → `recusada`, nada executado. A mesma ação pendente não é gravada duas vezes.

## Preparar o mês
- `POST /api/preparos` `{competencia?}` (padrão: o mês que se fecha) → 201 `{id, competencia, origem, iniciado_por,
  criado_em, clientes: [{cliente_id, cliente, situacao (travado | aguardando_aprovacao | revisar_fechamento | pronto),
  itens: [{tipo (bloqueio | aviso | proposta | ok), texto}], propostas: [id]}]}`. Confere em código, por cliente visível:
  lançamentos do mês, saúde das fontes, duplicidades do mês, contas sem grupo (classificador do motor), pendências que só
  o cliente resolve (o mesmo rascunho de `pedidos/rascunho`), os ajustes do fechamento prontos e o fechamento. O que der para resolver vira proposta
  (`origem: preparar_mes`, `referencia: preparo:<id>`); nada é executado. Rodar de novo não duplica propostas.
- `GET /api/preparos` → os 10 mais recentes com a contagem por situação; `GET /api/preparos/:id`.
- Automático: `dia_preparo_auto` (1 a 28) em `PUT /api/escritorio/configuracao` faz o agendador preparar o mês anterior
  de todos os clientes uma vez por mês, nesse dia.

## Rotinas do escritório (linguagem natural)
- `POST /api/rotinas/rascunho` `{texto}` → `{plano, descricao: [linhas], duvidas: [texto]}`. A IA (origem `rotina`) traduz
  o texto num plano feito só de blocos do catálogo; o código valida e escreve a `descricao`. Nada é gravado. Bloco fora
  do catálogo → 400. Sem IA no servidor → 400 (use o plano direto em `POST /api/rotinas`).
  Plano: `{nome, agenda: {tipo: mensal, dia 1..28} | {tipo: semanal, dia_semana 1..7} | {tipo: manual},
  passos: [{bloco: preparar_mes, mes: anterior|atual} | {bloco: gerar_rascunhos, mes} | {bloco: propor_pedidos_pendencia,
  minimo_itens}], clientes: null | [ids]}`.
- `POST /api/rotinas` `{plano, texto_original?}` → 201 (salvar é a aprovação). `GET /api/rotinas` (com as 5 últimas
  execuções), `PATCH /api/rotinas/:id` `{ativa}`, `DELETE /api/rotinas/:id`, `POST /api/rotinas/:id/executar` (agora).
- O agendador roda as rotinas ativas uma vez por período (mensal: no dia ou depois, se o servidor estava parado;
  semanal: no dia). Nenhum bloco altera a base: preparo, rascunhos de fechamento e propostas para aprovar.

## Oportunidades da carteira

O motor (`motor/src/oportunidades.rs`) encontra e calcula; a IA não entra. Só o
escritório (sócio e analista) acessa; o acesso de cliente recebe 403.

| Método | Rota | O que faz |
|---|---|---|
| GET | `/api/oportunidades` | Todas as oportunidades dos clientes visíveis, maior valor primeiro, cada cliente no último mês fechado. Corpo: `{itens, totais}` |
| GET | `/api/clientes/{id}/oportunidades?competencia=AAAA-MM` | As do cliente no mês (padrão: último mês fechado) |
| POST | `/api/clientes/{id}/oportunidades/decisao` | `{chave, decisao: "aceita" \| "descartada" \| "reabrir", competencia?}`; guarda o valor calculado no momento |

Cada item: `cliente_id, cliente, competencia, tipo (fator_r | das_a_mais | despesa_acima | despesa_pico | recebiveis_vencidos), chave, titulo,
natureza (economia_anual | economia_potencial | gasto_pontual | imposto_a_recuperar | caixa_a_recuperar | risco), valor_centavos, ressalva? (o que falta descontar do valor, mostrado ao lado dele: "antes do imposto de renda do sócio"), resumo, passos[],
premissas[], acao, mensagem_cliente, decisao`. `totais` soma por natureza, sem as descartadas; `antes_do_irpf_centavos` = parte da economia com essa ressalva; `encontrado_centavos` = economia por ano + imposto e caixa a recuperar (a manchete "Encontramos R$ X"; gasto a conferir e risco ficam fora). O painel do piloto traz
`oportunidades: {aceitas, descartadas, economia_anual_reais, pontual_reais, imposto_reais, caixa_reais, risco_reais}` do período.

## Reforma tributária (Simples: IBS/CBS no DAS ou por fora)

O motor (`motor/src/reforma.rs`) compara, em 12 meses, ficar com IBS/CBS dentro do DAS e optar pelo recolhimento por fora
(LC 214/2025, art. 41, § 3º). Só o escritório acessa; o acesso de cliente recebe 403.

| Método | Rota | O que faz |
|---|---|---|
| GET | `/api/clientes/{id}/reforma?competencia=AAAA-MM&b2b=&cbs=&ibs=` | `b2b` = % das vendas a empresas que tomam crédito (0–100; sem ele, a faixa medida nos compradores); `cbs` e `ibs` em % (padrão 2027: 10,4 e 0,1) |
| GET | `/api/reforma/decisao` | a próxima janela de opção para cada cliente do Simples da carteira (ver abaixo) |

Corpo: `empresa, parametros {ano, cbs, ibs}, anexo, faixa, aliquota_efetiva, fatia_cbs_ibs, fracao_b2b,
dentro {nome, custo_empresa, credito_clientes}, por_fora {…}, custo_extra, credito_extra,
indicacao (ficar_no_das | optar_por_fora | avaliar_com_clientes | confirmar_vendas, só sem `b2b`), resumo, passos[], premissas[],
legislacao [{norma, dispositivo, resumo, link}]`. A fatia de CBS+IBS no DAS é a de Cofins + PIS/Pasep na partilha da
LC 123/2006 (conferir com os Anexos XVIII a XXII da LC 214/2025); as alíquotas são parâmetros. Os resumos da legislação
são nossos, com link para o texto oficial. Conferir com especialista tributário antes de recomendar.

**Vendas a empresas medidas na base.** Sem `b2b`, a parte vem da receita bruta de 12 meses por comprador
(`motor::reforma::comprador`): só a S.A. conta como quem toma crédito cheio (a lei não a deixa entrar no Simples); CPF,
consumidor final e condomínio não tomam crédito; o resto, inclusive CNPJ, Ltda, ME e EPP, é desconhecido (a confirmar).
Faixa: mínima (desconhecido sem crédito), estimada (o meio) e máxima (desconhecido como quem toma crédito).

**Decisão da janela** (`GET /api/reforma/decisao`, só escritório): `{janela {abre, fecha, efeito_de, efeito_ate,
descricao, situacao (antes | aberta), dias}, parametros, itens: [{cliente_id, cliente, competencia, anexo, rbt12,
vendas {empresas, sem_credito, desconhecidas}, decisao {indicacao (optar_por_fora | confirmar_vendas |
avaliar_com_clientes | ficar_no_das), economia_semestre, credito_extra_semestre (no meio da faixa), credito_minimo_semestre,
credito_maximo_semestre, b2b_minima, b2b_estimada, b2b_maxima, resumo, passos[]}, motivo}], totais {clientes_simples, optar_por_fora, avaliar_com_clientes, ficar_no_das,
confirmar_vendas, sem_dados, economia_semestre}, premissas[]}`. Três simulações por cliente (vendas a empresas mínima,
estimada e máxima); se a indicação muda dentro da faixa, fica `confirmar_vendas`. O semestre é metade da conta anual.
Janelas (`motor::reforma::proxima_janela`): março (1º a 31) para julho a dezembro; setembro (1º a 30) para janeiro a
junho do ano seguinte; em 2026, setembro foi até 30/10 (Resolução CGSN 194/2026). Calendário a conferir no Portal do
Simples a cada semestre.

## Diagnóstico do cliente (a página que o escritório leva)
O servidor (`backend/src/diagnostico.rs`) junta a decisão da janela e as oportunidades já calculadas pelo motor e
escreve os textos para o cliente; o navegador só mostra, imprime e copia. Só escritório (o papel cliente recebe 403).

| Método | Rota | Descrição |
|---|---|---|
| GET | `/api/diagnosticos` | A carteira: `{janela, itens: [{cliente_id, cliente, destaques[], reforma_indicacao, oportunidades, encontrado_centavos}]}`, maior valor encontrado primeiro |
| GET | `/api/clientes/{id}/diagnostico` | O diagnóstico de um cliente (ver abaixo) |

`{escritorio, preparado_por, contato, cliente_id, cliente, cnpj (formatado), gerado_em, competencia, manchete {rotulo,
valor_centavos | null, legenda, texto}, destaques [{rotulo, valor_centavos, legenda}], janela | null, pontos [{numero,
natureza (reforma | economia_anual | economia_potencial | gasto_pontual | caixa_a_recuperar | risco), rotulo_natureza,
titulo, valor_centavos, legenda, resumo, recomendacao | null, detalhe | null, acao, proximo_passo, quando, comparacao
{unidade (brl | pct), sufixo, barras [{rotulo, valor, destaque}], referencia | null} | null, passos[], premissas[],
chave | null, competencia | null, em_aberto}], reforma_motivo, totais, descartadas, avisos[], texto}`.

- `manchete`: a capa. "Encontramos" com economia por ano + caixa; sem isso, a decisão da janela; sem nada, "Nenhum
  ponto de atenção".
- `pontos`: a decisão da janela e as oportunidades, já na ordem do plano de ação (urgência, depois maior valor). A
  decisão da janela não tem `chave`; `em_aberto` diz quais ainda não foram decididas (o botão "marcar como levadas").
- `comparacao`: os números do gráfico, calculados no motor (fator R contra 28%, padrão contra o mês ou os 3 últimos
  meses, maiores devedores, custo no semestre no DAS e por fora). Sem gráfico quando não há o que comparar.
- Oportunidade descartada pelo escritório fica de fora; aberta e aceita entram. Os destaques têm um número por unidade
  (economia por ano, caixa, a decisão no semestre, gastos a conferir, risco), nunca somados entre si.
- `avisos` é para o escritório antes de entregar e não entra em `texto` (a versão para e-mail ou mensagem).

## Piloto (gate de 30 dias)
Tudo contado em código; nada é estimado pela IA. Sem amostra suficiente (5 casos), o critério fica `sem_dados`, nunca
`atingiu`.
- `GET /api/piloto?de=AAAA-MM-DD&ate=AAAA-MM-DD` (sócio; padrão: do início do piloto, ou últimos 30 dias, até hoje) →
  `{periodo, configuracao, veredito (parar | continuar | ajustar | medindo), criterios: [{id (queda_tempo | sem_edicao |
  aprovacao | custo | numero_errado), nome, meta, valor, situacao (atingiu | nao_atingiu | sem_dados | parar), detalhe}],
  fechamentos {gerados, revisados, sem_edicao, minutos_declarados {n, mediana, p75}, horas_ate_revisao {n, mediana, p75}},
  linha_de_base {minutos_por_fechamento, registros}, propostas {total, aprovadas, recusadas, falharam, pendentes,
  taxa_aprovacao, horas_ate_decisao_mediana, por_tipo, por_origem}, ia {chamadas, erros, correcoes_do_verificador,
  custo_usd, custo_reais, custo_por_cnpj_mes_reais, cnpjs, por_origem}, leitura, eventos, ocorrencias, clientes: [...],
  capacidade, preco {situacao (calculado | sem_dados | sem_ganho), detalhe, horas_poupadas, horas_poupadas_conservador,
  custo_hora, valor_cliente, valor_conservador, adicional_plataforma, teto, preco, avaliacao (dentro |
  acima_do_conservador | acima_da_plataforma | acima_do_valor), sobra_cliente, parcela, fechados, total_periodo,
  valor_periodo, passos[]}, extrato: [{competencia, fechados: [{cliente_id, cliente, revisado_por, revisado_em}],
  fora: [{cliente_id, cliente, motivo}], total}]}`.
  Queda de tempo = 1 − mediana dos minutos declarados ÷ mediana do mês zero. Custo por CNPJ/mês = custo da IA no período
  × cotação ÷ clientes da carteira ÷ (dias ÷ 30). "Horas até a revisão" é tempo corrido, não esforço.
  **Preço por cliente fechado:** valor = (mês zero − mediana dos minutos) ÷ 60 × custo da hora; teto = o menor entre o
  valor com o p75 dos minutos e o adicional por cliente das plataformas; sobra = valor − preço. Cliente fechado = fechamento
  da competência revisado no período (o `extrato` lista quem entra e quem fica de fora, com o motivo).
- `PUT /api/piloto/configuracao` (sócio) `{inicio?, mensalidade_centavos?, cotacao_dolar, meta_queda_tempo,
  meta_sem_edicao, meta_aprovacao, meta_custo, fechamentos_mes?, honorario_centavos?, custo_hora_centavos?,
  adicional_plataforma_centavos?}` (metas como fração 0..1; padrões 0,40 / 0,60 / 0,50 / 0,10). `mensalidade_centavos`
  é o preço da Ledvia por cliente fechado.
- `POST /api/piloto/linha-de-base` (sócio) `{minutos_por_fechamento, cliente_id?, competencia?, observacao?}` → 201;
  `DELETE /api/piloto/linha-de-base/:id`.
- `POST /api/piloto/ocorrencias` (toda a equipe) `{tipo: numero_errado_ao_cliente | erro_pego_na_revisao | outro,
  descricao, cliente_id?, competencia?}` → 201. Uma `numero_errado_ao_cliente` no período muda o veredito para `parar`.
- `POST /api/piloto/eventos` (toda a equipe) `{tipo: alerta_gerou_acao | alerta_sem_acao | resposta_util |
  resposta_nao_util, cliente_id?, referencia?}` → 204.
- `GET /api/piloto/exportar?de&ate` (sócio) → CSV (`;`, vírgula decimal), uma linha por cliente.
- Revisão de fechamento aceita `minutos` (1 a 600) declarados pelo revisor; reabrir apaga.

## Fechamento mensal
- `POST /api/clientes/:id/fechamentos` `{"competencia": "2026-11", "sem_movimento"?: true}` → `Fechamento`. Mês sem
  lançamento (cancelado não conta) → **409** `{erro, sem_lancamento: true}` com o que fazer; `sem_movimento: true` é a
  confirmação do contador de que a empresa ficou sem movimento, e o texto sai com essa pendência.
- Receita ou despesa sem grupo da DRE entra em `explicacao.pendencias` com o valor, também quando a IA escreve o texto.
- `GET /api/clientes/:id/fechamentos/:competencia/pendencias` (escritório) → `{itens: [{origem: "sem_lancamento" |
  "sem_grupo" | "checklist", titulo, detalhe, centavos, link}]}`: o que falta para aprovar. Não há
  total: o mesmo valor pode estar em mais de um item. Item do checklist aceito com ressalva ou "não se aplica" não entra.
- `GET /api/clientes/:id/fechamentos/:competencia/resumo-revisao` (escritório) → `{decidi, supus, olhe}`, cada um
  `{partes: [{texto, centavos, link}], detalhe}`: as três linhas do topo do rascunho. `decidi`: contagens do que as regras
  resolveram sozinhas (lançamentos em conta com grupo dado pelo nome, movimentos do extrato casados por valor e data, notas
  de venda com receita). `supus`: a maior conta com grupo dado só pelo nome que nenhum mês aprovado tem, e as provisões do
  mês. `olhe`: o item de maior valor que pede decisão, um só. `centavos` 0 = contagem; não some os valores: podem ser o
  mesmo dinheiro. Linha sem partes traz em `detalhe` que não há nada. A tela só pede para rascunho; 404 (demonstração
  gravada antes da rota) esconde o resumo.
- `GET /api/clientes/:id/fechamentos` → `[Fechamento]` (mês mais recente primeiro; um por cliente e mês —
  gerar de novo substitui). Para o papel `cliente`, só os **revisados**.
- `POST /api/clientes/:id/fechamentos/:competencia/revisao` `{nota?, minutos?, confirmar_pendencias?, versao?}` → `Fechamento` + `avisos_enfileirados`:
  `versao` é a do fechamento que estava na tela; se ele mudou depois (gerado de novo ou texto editado) → **409**.
  marca como revisado (congela). Avisa por e-mail (caixa de saída) cada acesso de cliente da empresa.
  Com item por resolver e sem `confirmar_pendencias: true` → **409** `{erro, pendencias}` (a mesma lista do GET). Confirmado,
  a auditoria ganha a linha `APROVADO COM PENDÊNCIAS` com o mês em `caminho` e os itens e valores em `detalhe` (que sai se a empresa for excluída).
- `DELETE /api/clientes/:id/fechamentos/:competencia/revisao` → reabre como rascunho.
- `GET /api/clientes/:id/fechamentos/:competencia/exportar` → o relatório do mês em `.xlsx` (abas Resumo, DRE, O que mudou e
  Lançamentos; totais em fórmula), com o nome e o logo do escritório (`/api/escritorio/marca`). Mês não revisado sai marcado como prévia em todas as abas e com `-previa` no nome;
  para o papel `cliente`, mês não revisado → **404**. Rascunho desatualizado → **409**. Cada download fica na auditoria.
- `Fechamento.desatualizado`: os lançamentos (ou as notas fiscais de venda do mês) mudaram depois do rascunho. Revisar devolve `409`; gere de novo antes.
- `Fechamento.mudou_depois: {dre, caixa}` (só em mês aprovado): a base mudou depois da aprovação? `dre` olha o resultado e
  cada linha da DRE; `caixa`, entradas e saídas. Os números aprovados seguem congelados.
- Gerar de novo um fechamento revisado → **409** (reabra antes).
- `GET /api/clientes/:id/avisos` (escritório) → `[{id, canal, destino, assunto, corpo, status: "pendente"|"enviado"|"falhou", criado_em, enviado_em, erro}]`

Memória entre meses: a geração lê o fechamento do mês anterior. Por regras, alertas que persistem ganham
"Ponto recorrente" e perguntas repetidas viram "Retomando a pergunta de …"; com IA, títulos e perguntas do mês
anterior vão no pedido com a instrução de não repetir.

```json
{
  "id": 1, "competencia": "2026-11", "gerado_por": "claude-opus-5-5" | "regras", "gerado_em": "...",
  "status": "rascunho" | "revisado", "revisado_por": null, "revisado_em": null, "nota_revisao": null,
  "verificacao": {"total": 17, "verificados": 17, "nao_verificados": []},
  "metricas": {
    "dre": [{"grupo": "receita_bruta", "rotulo": "Receita bruta", "valor": 0, "anterior": 0, "variacao_pct": 0.0}],
    "resultado": 0, "margem": 0.0,
    "caixa": {"entradas": 0, "saidas": 0, "saldo": 0},
    "a_receber_vencido": {"valor": 0, "qtd": 0}, "a_pagar_vencido": {"valor": 0, "qtd": 0},
    "maiores_despesas": [{"categoria": "...", "valor": 0, "anterior": 0, "variacao_pct": 0.0}],
    "concentracao_receita": [{"contraparte": "...", "valor": 0, "participacao": 0.0}],
    "notas_vs_receita": {"notas_saida": 0, "receita_lancada": 0, "diferenca": 0},
    "qualidade": {"sem_categoria": 0, "movimentos_nao_conciliados": 0, "duplicidades_suspeitas": 0}
  },
  "explicacao": {
    "resumo_executivo": "texto",
    "destaques": [{"titulo": "...", "explicacao": "..."}],
    "alertas": [{"severidade": "alta"|"media"|"baixa", "titulo": "...", "detalhe": "...", "acao_sugerida": "..."}],
    "perguntas_para_o_cliente": ["..."],
    "pendencias": ["..."]
  }
}
```

## FP&A (leitura rápida, orçado × realizado, projeção)
Tudo é calculado em SQL/Rust, de forma determinística; a IA só explica (ferramenta `analisar_fpa` do agente).

- `GET /api/clientes/:id/fpa?competencia=AAAA-MM` (padrão: último mês fechado) → `LeituraFpa`.
  400 se a competência for inválida, 404 se o cliente não existir.
- `PUT /api/clientes/:id/orcamento` `{"competencia": "2026-11", "linhas": [{"grupo": "receita_bruta", "valor": 450000}]}`
  → `LeituraFpa` já recalculada. Substitui o orçamento do mês inteiro. 400 para grupo desconhecido ou valor negativo.
  Sem orçamento salvo, a referência é a **média dos 3 meses anteriores** (`orcamento_origem: "referencia_automatica"`).
- `POST /api/clientes/:id/orcamento/importar` multipart (`arquivo`: .csv, .xlsx ou .xls) → `{meses: ["2027-01"], linhas}`.
  Formato longo (colunas competência, grupo, valor) ou largo (grupo + um mês por coluna: `jan/2027`, `01/2027`,
  `2027-01`). Grupos pelo id ou pelo rótulo (`Receita bruta`, `CMV`, `Faturamento`…); linhas "Total" ignoradas.
  Cada mês presente substitui o orçamento daquele mês. 400 com a linha de cada erro.
- `GET /api/clientes/:id/plano-contas` (escritório) → `{grupos: [{grupo, rotulo}], contas: [{id, nome, tipo, grupo,
  rotulo_grupo, manual, sugerido, lancamentos, total}]}`
- `PUT /api/clientes/:id/plano-contas/:categoria` `{grupo}` → conta atualizada; `{grupo: null}` volta à sugestão
  automática. A escolha manual nunca é sobrescrita por uma ingestão.

**Papéis de trabalho** (escritório). Valores em centavos. Sem `competencia`, o mês que o escritório está fechando.
- `GET /api/clientes/:id/papeis?competencia` → `{competencia, papeis: [{conta, nome, classe, saldo_contabil,
  tipo_suporte: "extrato"|"titulos_receber"|"titulos_pagar"|"informado", suporte, fonte_suporte, itens_automaticos,
  qtd_itens_automaticos, itens_manuais, qtd_itens_manuais, nao_explicada, situacao: "sem_suporte"|"com_diferenca"|
  "conciliado"|"preparado"|"revisado"|"desatualizado", preparado_por, preparado_em, revisado_por, revisado_em, nota}],
  totais: {contas, revisadas, preparadas, conciliadas, com_diferenca, sem_suporte, desatualizadas, maior_nao_explicada}}`.
  Uma linha por conta analítica do ativo, passivo e PL com saldo ou movimento no mês. `nao_explicada = saldo_contabil −
  suporte − itens` (itens: + o livro tem a mais que o documento).
- `GET /api/clientes/:id/papeis/:conta?competencia` → `{competencia, papel, itens: [{id, descricao, centavos, criado_por,
  criado_em}], automaticos: [{origem, motivo, data, descricao, centavos}], aging: [{chave, rotulo, qtd, centavos}],
  contrapartes, contas_do_extrato, equipe_unica}`. `origem`: extrato | livro | transito_extrato | transito_livro |
  outra_conta_extrato | outra_conta_livro (os pares em trânsito e em outra conta vêm todos; os outros dois, os 50 maiores).
- `PUT /api/clientes/:id/papeis/:conta` `{competencia?, suporte_centavos?, fonte_suporte?, nota?}` → detalhe.
  `suporte_centavos` só em contas `informado`.
- `POST /api/clientes/:id/papeis/:conta/itens` `{competencia?, descricao, centavos}` → 201, detalhe;
  `DELETE /api/clientes/:id/papeis/:conta/itens/:item?competencia` → detalhe.
- `POST /api/clientes/:id/papeis/:conta/assinar` `{competencia?, acao: "preparar"|"revisar"|"reabrir"}` → detalhe.
  Preparar exige documento e diferença zero, ou nota. Revisar exige papel preparado e atual e pessoa diferente de quem
  preparou (salvo escritório com uma pessoa só na equipe). A assinatura guarda saldo, documento e itens: mudou, `desatualizado`.
- Contas bancárias: a mesma conta com nomes diferentes (ERP e extrato) vira uma só quando ao menos 3 e 80% dos movimentos
  conciliados de uma caem nos títulos da outra; o saldo inicial é o do cadastro mais antigo com saldo ou data. Vale para
  o balancete, o razão e o diário.

**Ajustes do fechamento** (escritório). Sem `competencia`, o mês que o escritório está fechando. O agente acha e calcula
em código; nada muda sem aprovação (as propostas são `acoes` do tipo `ajuste_contabil`).
- `GET /api/clientes/:id/ajustes?competencia` → `{competencia, itens: [{ajuste, chave, especie, data, descricao, conta,
  centavos, efeito, categoria, tipo_lancamento, motivo, calculo: [texto], pronto, proposta: {id, estado, erro}|null}],
  avisos: [texto], bloqueio: texto|null, aplicados: [{id, especie, descricao, centavos, lancamento_id, aprovado_por,
  aprovado_em, desfeito_por, desfeito_em}], categorias: [{id, nome, tipo, grupo}], totais: {encontrados, prontos,
  pendentes, efeito_a_decidir, aplicados, efeito_aplicado}}`. `centavos` é o valor do item; `efeito`, o efeito no
  resultado do mês (+ aumenta, − reduz; conta fora da DRE: 0).
- Espécies (`ajuste.especie`):
  - `lancar_movimento {movimento_id, categoria_id?, nova_categoria?: {nome, grupo}}`: movimento do mês sem lançamento vira
    lançamento quitado na conta da contabilidade (a do ERP quando o extrato tem outro nome), já conciliado. Categoria: a mais
    frequente entre lançamentos de descrição parecida nos últimos 12 meses (60% e 2 ou mais); senão palavras do extrato
    (tarifa, IOF, juros, rendimento) e, sem conta para isso, `nova_categoria`. Sem categoria: `pronto: false`.
  - `conciliar {movimento_id, lancamento_id}`: há título pago compatível (pontuação da conciliação assistida; `pronto`
    com 80 pontos ou mais).
  - `definir_conta {lancamento_id, conta_bancaria_id}`: título pago sem conta cujo movimento conciliado está no extrato.
    A conta fica marcada como manual (a sincronização não desfaz).
  - `provisionar {competencia, contraparte_id, centavos, categoria_id?}`: despesa da contraparte nos 3 meses anteriores e
    nenhuma no mês; valor = mediana dos 3; só com o mês encerrado e com lançamentos no mês; contas fora da DRE ficam de fora.
    Vira título em aberto com o dia e o prazo da última despesa.
  - `estornar_provisao {lancamento_id}`: a provisão do escritório e a despesa real da mesma contraparte no mesmo mês.
  - Crédito e débito de mesmo valor em contas diferentes a até 3 dias: transferência, vai para `avisos`.
- `POST /api/clientes/:id/ajustes/agente` `{competencia?}` → `{propostas_novas, nao_propostos: [texto], painel}`. Propõe os
  itens `pronto` sem proposta (`origem: agente_fechamento`); recusados não voltam; rodar de novo não duplica.
- `POST /api/clientes/:id/ajustes/propor` `{ajuste}` → proposta (`origem: escritorio`), p.ex. com a categoria escolhida.
- `PUT /api/clientes/:id/ajustes/propostas/:proposta` `{categoria_id}` → troca a categoria de uma proposta pendente.
- Aprovar e recusar: `POST /api/acoes/:id/aprovar|recusar`. Ao aprovar, o ajuste é aplicado e registrado.
- `POST /api/clientes/:id/ajustes/:ajuste/desfazer` → 204 (lançamento criado sai; conciliação volta e o par fica recusado;
  conta volta a vazia; provisão estornada reabre). Mês com fechamento revisado não recebe nem desfaz ajuste (400).

**Checklist de fechamento** (escritório). Sem `competencia`, o mês que o escritório está fechando.
- `GET /api/clientes/:id/checklist?competencia` → `{cliente_id, competencia, itens: [{id, titulo, descricao,
  automatica, prazo, ordem, avulso, responsavel_id, responsavel, status: "pendente"|"feito"|"nao_se_aplica",
  situacao: "feito"|"pendente"|"nao_se_aplica"|"ressalva", atrasado, concluido_por, concluido_em, nota,
  verificacao: {ok, qtd, centavos, detalhe, link} | null, transicao: string | null, estimativa: {centavos, legenda,
  passos[], premissas[]} | null}], progresso: {total, concluidos, atrasados,
  maior_pendente: {titulo, centavos}|null, proximo_prazo}, equipe: [{id, nome}]}`. Não há total em R$: dois itens podem falar do
  mesmo dinheiro. Pelo mesmo motivo, `verificacao.centavos` de qualidade, contabil, papeis e conciliacao é o do maior caso. Itens do modelo criados na primeira leitura do mês.
  Automáticos (`automatica`: fontes, duplicidades, categorias, plano_contas, conciliacao, qualidade, contabil, papeis, pedidos,
  fechamento_gerado, fechamento_revisado) são recalculados a cada leitura e ficam "feito" sozinhos quando passam.
- **Transição da reforma** (só a `competencia` do último mês de PIS/Cofins, hoje 2027-02, em `ULTIMA_COMPETENCIA`; clientes do Lucro Presumido e do Real): o código cria itens com
  `transicao` (ultimo_pis_cofins, saldo_credor só no Real, retencao_servicos se há receita de serviços, primeira_cbs),
  antes do fechamento, com o valor em jogo em `estimativa` (`motor/src/transicao.rs`). Concluir é manual; não se
  apagam como avulsos. Base: o próprio mês depois que ele termina; antes disso, a média dos 3 últimos meses terminados.
- `PATCH /api/clientes/:id/checklist/:item` `{status?, responsavel_id?, nota?}` → checklist do mês. `nao_se_aplica`
  exige nota; `feito` num automático que falha exige nota (vira `ressalva`). Responsável: sócio ou analista do escritório.
- `POST /api/clientes/:id/checklist` `{competencia?, titulo, prazo?}` → 201, item avulso só deste mês (prazo padrão:
  5º dia útil). `DELETE /api/clientes/:id/checklist/:item` → 204, só avulsos.
- `GET /api/checklist?competencia` → `{competencia, clientes: [{cliente_id, cliente, progresso, pendentes}]}`, mais
  atrasados primeiro.
- `GET /api/checklist/modelo` → `{itens: [{id, titulo, descricao, automatica, dia_util, ordem, ativo}], automaticas}`;
  `PUT` (só sócio) `{itens}` salva a lista inteira, na ordem: sem `id` cria; os que faltam são apagados (manuais) ou
  desativados (automáticos). Itens pendentes dos meses acompanham título, descrição e prazo.
- Prazo: n-ésimo dia útil do mês seguinte (segunda a sexta, menos feriados nacionais e Sexta-feira Santa; Carnaval e
  Corpus Christi contam como úteis; feriados estaduais e municipais ainda não entram).

**Contabilidade em partidas dobradas** (escritório; gerada em código a partir dos títulos, nada é gravado).
Período `de`/`ate` em `AAAA-MM`; sem eles, o último mês fechado. 400 para período inválido ou conta inexistente.
Plano: 1 Ativo (1.1.1.01.NNN bancos, 1.1.1.01.999 sem conta bancária, 1.1.2.01 Clientes), 2 Passivo e PL
(2.1.1.01 Fornecedores, 2.1.9.01 transitória fora do resultado, 2.3.1.01 abertura, 2.3.2.01 resultados acumulados),
3 Receitas e 4 Custos e despesas, com uma sintética por grupo da DRE e uma analítica por categoria. Resultado de anos
anteriores vai para 2.3.2.01. **Regras a validar com um contador antes de uso fiscal.**
- `GET /api/clientes/:id/contabil/balancete?de&ate` → `{de, ate, linhas: [{codigo, nome, classe, natureza: "D"|"C",
  sintetica, nivel, saldo_anterior, debitos, creditos, saldo_final}], total_debitos, total_creditos, resultado, ativo,
  passivo, patrimonio_liquido, resultado_exercicio, conferencias: [{nome, ok, detalhe}]}`. Saldos com sinal pela
  natureza da conta (positivo = saldo do lado da natureza).
- `GET /api/clientes/:id/contabil/razao?conta&de&ate&limite` (limite 1–5000, padrão 500) → `{conta, de, ate,
  saldo_anterior, debitos, creditos, saldo_final, linhas: [{numero, data, historico, contrapartida, debito, credito,
  saldo, origem}], total_linhas, linhas_completas}`. Conta sintética soma as filhas. Totais sempre do período inteiro;
  `linhas_completas: false` quando a página encheu antes do fim (aí `total_linhas` é só o que foi lido).
- `GET /api/clientes/:id/contabil/diario?de&ate&inicio&limite` (limite 1–1000, padrão 200) → `{de, ate, total, inicio,
  lancamentos: [{numero, data, evento: "abertura"|"competencia"|"pagamento", historico, origem,
  partidas: [{conta, nome, debito, credito}]}]}`. `origem` é o id do título (leva ao recibo e à fonte).

**Exportação para o Domínio** (equipe do escritório; o cliente final recebe 403). O arquivo usa o leiaute de lote com
separador do Domínio: `|0000|CNPJ|` uma vez, e para cada par débito/crédito `|6000|X||||` seguido de
`|6100|dd/mm/aaaa|conta débito|conta crédito|valor||histórico||||`. Contas pelo **código reduzido** do Domínio (do
de-para), valor com vírgula e sem ponto de milhar, histórico sem acento e sem `|`, fim de linha CRLF, só ASCII.
Lançamento com várias partidas vira pares com os mesmos totais por conta (`motor/src/dominio.rs`). Saldos de abertura
ficam fora. **Conferir o leiaute na primeira importação real (regras-para-validar, item 28).**
- `GET /api/clientes/:id/dominio?competencia` (padrão: último mês fechado) → `{competencia, cnpj, fechamento,
  revisado_em, pronto, pendencias: [texto], lancamentos, lotes, total, abertura_fora, mesma_conta, contas: [{conta,
  nome, codigo_dominio, mudou, debitos, creditos, a_classificar}], avisos: [texto], ja_exportado: [{id, competencia,
  lotes, total, gerado_por, gerado_em}]}`. `pronto` só com o fechamento da competência **revisado**, CNPJ de 14
  dígitos e todas as contas usadas com código. `mudou`: havia de-para, mas a conta mudou de nome desde então (o
  de-para não vale até ser confirmado). `a_classificar`: conta transitória ou "sem categoria" (aviso, não trava).
- `PUT /api/clientes/:id/dominio/contas` `{contas: [{conta, nome, codigo}]}` → `{salvas}`. `codigo` é o código
  reduzido (só dígitos; zeros à esquerda saem); vazio apaga. Código inválido → 400, nada é salvo.
- `GET /api/clientes/:id/dominio/exportar?competencia` → `text/plain` (`dominio-<cnpj>-<AAAA-MM>.txt`); 400 com as
  pendências quando não está pronto. Cada download fica em `exportacoes_contabeis` (lotes, total, sha256, quem, quando)
  e volta em `ja_exportado`: importar o mesmo mês duas vezes duplica os lançamentos no Domínio.

```json
{
  "competencia": "2026-11",
  "orcamento_origem": "manual" | "referencia_automatica",
  "realizado_origem": "fechamento_revisado" | "base",
  "sazonal": false,
  "orcado_vs_realizado": [{"grupo": "receita_bruta", "rotulo": "Receita bruta", "natureza": "receita" | "despesa",
    "orcado": 0, "realizado": 0, "desvio": 0, "desvio_pct": 0.0, "efeito": "favoravel" | "desfavoravel" | "neutro"}],
  "totais": {"receita_orcada": 0, "receita_realizada": 0, "despesa_orcada": 0, "despesa_realizada": 0,
    "resultado_orcado": 0, "resultado_realizado": 0, "desvio_resultado": 0},
  "projecao": [{"competencia": "2027-01", "projetado": true, "receita": 0, "despesa": 0, "resultado": 0,
    "faixa": 0, "caixa": 0}],
  "metodo_projecao": "texto",
  "indicadores": {"margem_bruta": 0.0, "margem_liquida": 0.0, "ponto_equilibrio": 0, "folga_equilibrio": 0.0,
    "prazo_recebimento_dias": 0, "prazo_pagamento_dias": 0, "crescimento_receita_3m": 0.0,
    "caixa": 0, "runway_meses": null},
  "resumo": "os 3 achados mais importantes, em texto",
  "insights": [{"tom": "critico" | "atencao" | "bom" | "neutro", "titulo": "...", "texto": "..."}],
  "calculado_em_ms": 4.4
}
```

## Contas: convite, senha, segundo fator e cadastro
- `POST /api/cadastro` `{escritorio, nome, email, senha}` → `Sessao` (201). Só com `CADASTRO_ABERTO=1`; senão 403
- `POST /api/usuarios` sem `senha` → cria o acesso e envia **convite** por e-mail (link válido por 72 h) ·
  `POST /api/usuarios/:id/convite` (sócio) reenvia
- `POST /api/senha/esqueci` `{email}` → **202 sempre** (não revela se o e-mail existe; até 3 pedidos/h; link de 60 min)
- `GET /api/senha/token?token=` → `{finalidade: "redefinir"|"convite", email, nome}` ou **410** se vencido/usado
- `POST /api/senha/redefinir` `{token, senha}` → derruba as sessões abertas do usuário
- `POST /api/2fa/iniciar` → `{segredo, uri}` (otpauth, para QR) · `POST /api/2fa/ativar` `{codigo}` → `{codigos}`
  (10 códigos de recuperação, mostrados uma vez) · `POST /api/2fa/desativar` `{senha, codigo}` → 204 (apaga os
  códigos). TOTP (RFC 6238, 30 s, ±1 passo, sem reuso do mesmo código)
- **Códigos de recuperação** (`xxxxx-xxxxx`, uso único, no banco só o SHA-256): valem no lugar do código do aplicativo
  no `login`, no `desativar` (trocar de celular) e para gerar novos. Maiúsculas, espaços e traço não importam.
  Cada uso vai para a caixa de saída (e-mail "Código de recuperação usado", com quantos restam).
  `GET /api/2fa/codigos` → `{restantes, total}` · `POST /api/2fa/codigos` `{senha, codigo}` → `{codigos}` (os antigos
  deixam de valer)
- `DELETE /api/usuarios/{id}/2fa` (sócio): zera o segundo fator de alguém da equipe que perdeu celular e códigos;
  encerra as sessões da pessoa e manda e-mail a ela. Não vale para o próprio sócio (400)
- Com `EXIGIR_2FA_SOCIO=1`, o sócio sem segundo fator recebe **403** `{exige_segundo_fator: true}` em tudo,
  menos `/api/2fa/*`, `/api/eu` e `/api/logout`

## Fila de fechamentos
- `GET /api/fechamentos/fila?competencia=` → `{competencia, itens: [{cliente_id, cliente, status: "sem_fechamento"|"rascunho"|"revisado",
  gerado_por, gerado_em, revisado_por, numeros_sem_origem, alertas, alertas_altos, edicoes,
  sem_grupo (R$ do mês sem grupo da DRE), sem_lancamento}]}` na ordem de trabalho (sem fechamento → rascunho com problema → rascunho → revisado)
- `POST /api/fechamentos/lote` `{competencia}` → **202** `Lote` (gera todos em segundo plano, 3 por vez; pula revisados e
  meses sem lançamento, que saem em `detalhes` com `resultado: "sem_lancamento"` e somam em `pulados`;
  falhas viram alerta por e-mail ao sócio) · `GET /api/fechamentos/lotes` · `GET /api/fechamentos/lotes/:lote`
- `GET|PUT /api/escritorio/configuracao` `{dia_fechamento_auto: 1..28 | null}` (PUT: sócio) — no dia, o agendador gera os
  rascunhos do mês anterior sozinho
- `GET /api/escritorio/marca` (todos os papéis) → `Marca = {nome, nome_padrao, logo: {largura, altura, versao} | null}`: o nome e o
  logo que saem no PDF e no Excel do fechamento. O escritório vem sempre da sessão.
  - `PUT /api/escritorio/marca` `{nome}` (sócio) → `Marca`. Até 80 letras; vazio volta ao nome do cadastro.
  - `PUT /api/escritorio/marca/logo` (sócio), com o arquivo no corpo → `Marca`. Só PNG ou JPEG, reconhecido pelo conteúdo (o
    `Content-Type` é ignorado), até 500 KB (**413**) e de 16 a 2000 pixels de lado; fora disso, **400**. Metadados são retirados.
  - `DELETE /api/escritorio/marca/logo` (sócio) → `Marca`.
  - `GET /api/escritorio/marca/logo` (todos os papéis) → a imagem, com `nosniff`, `Content-Security-Policy: default-src 'none'; sandbox`
    e `Cache-Control: private, no-cache` + `ETag`. Sem logo, **404**.
- `PUT /api/clientes/:id/fechamentos/:competencia/explicacao` `Explicacao` → `Fechamento` (só rascunho; os números do
  texto editado passam pela mesma conferência) · `GET .../edicoes` → histórico `[{id, usuario_nome, editado_em, explicacao_antes, explicacao_depois, verificacao}]`

## Higiene dos dados (sempre com aceite)
- `GET /api/clientes/:id/sugestoes/categorias` → `[{lancamento_id, descricao, valor, categoria_id, categoria, confianca, base, motivo}]` ·
  `POST .../sugestoes/categorias/aceitar` `{itens: [{lancamento_id, categoria_id}]}` → `{aplicados}` (categoria aceita
  vira manual: a próxima sincronização não a sobrescreve)
- `GET /api/clientes/:id/sugestoes/conciliacao` → `[{movimento_id, data, valor, descricao, candidatos: [{lancamento_id, pontos, motivos}]}]`
- `POST /api/clientes/:id/conciliacao` `{movimento_id, lancamento_id}` → 204 (409 se não compatível) ·
  `DELETE /api/clientes/:id/conciliacao/:movimento` → 204 (o par desfeito não volta a ser ligado automaticamente)

## Número com recibo, ponte, Simples e cenários
- `GET /api/clientes/:id/recibo?competencia=&grupo=&limite=` → `{competencia, grupo, rotulo, formula, total, qtd, confere,
  lancamentos: [{id, data_competencia, descricao, contraparte, categoria, valor, fonte, bruto_id}]}`. `grupo` = grupo da DRE,
  `receita`, `despesa` ou `nao_classificado_receita|despesa`; `confere` = soma direta == número da DRE
- `GET /api/clientes/:id/lancamentos/:lanc/origem` → `{lancamento, entidade, id_externo, payload, recebido_em, ingestao_id}`
  (`payload` = o registro exatamente como veio da fonte)
- `GET /api/clientes/:id/ponte?competencia=` → `{competencia, competencia_anterior, resultado_anterior, resultado_atual,
  passos: [{grupo, rotulo, anterior, atual, efeito}], confere}`
- `GET /api/clientes/:id/por-que-mudou?competencia=` → `{competencia, competencia_anterior, resultado_anterior,
  resultado_atual, variacao, causas: [{tipo, titulo, efeito, detalhe, passos}], confere, resumo, mensagem_cliente}`.
  `tipo` ∈ `volume` (nº de vendas × ticket anterior), `valor_medio` (Δticket × vendas atuais), `receita`,
  `devolucao` (devolução lançada na conta de receita; não conta como venda),
  `proporcional` (custo que acompanhou a receita), `fora_da_proporcao`, `conta` (categoria), `outras`.
  Σ efeitos == variação ao centavo (`confere`). Calculado em `motor::causas::explicar`; sem IA.
  Causas do tipo `conta` trazem `conta` (nome da categoria). Para o escritório, a resposta traz também a **memória do
  escritório**: `anotacoes` (do mês), `anteriores` (a anotação mais recente de cada conta que é causa agora, de meses
  anteriores) e `sem_nao_recorrentes: {contas, retirado, resultado_atual, resultado_recorrente, variacao_recorrente, passos}
  | null` (resultado como se as contas anotadas "não se repete" tivessem ficado no nível do mês anterior;
  `motor::causas::sem_nao_recorrentes`). O papel cliente recebe só as causas.

## Caixa das próximas 13 semanas
- `GET /api/clientes/:id/caixa-13-semanas` (também o papel cliente) → `{data_base, tem_saldo, saldo_atual, semanas: [{semana,
  inicio, fim, saldo_inicial, entradas, saidas, saldo_final, itens: [{data, sentido: "entrada"|"saida", origem:
  "titulo"|"mensal"|"frequente", descricao, valor, regra}], outros_qtd, outros_entradas, outros_saidas}], menor_saldo,
  semana_menor, primeira_negativa, falta, duvidosos, duvidosos_qtd, total_duvidoso, resumo, alavancas, premissas}`. Cada
  semana lista os 40 maiores itens (`itens`, por data); o resto vem somado em `outros_*` e já está em `entradas`/`saidas`.
  `duvidosos` traz os 40 maiores; `duvidosos_qtd` diz quantos são e `total_duvidoso` soma todos. 404 sem extrato nem pagamentos. Calculado em `motor::caixa::prever`:
  data base = último dia do extrato; saldo = saldo inicial + extrato; a receber no vencimento + atraso típico do cliente
  (mediana); vencido há mais de 30 dias fica fora (duvidoso); a pagar no vencimento; contas mensais (nos 3 períodos de 30
  dias, até 2 vezes em cada) no dia típico pela mediana, se não houver título perto; contas frequentes pela média semanal
  dos 90 dias, a partir do prazo típico. Sem extrato (`tem_saldo: false`) o saldo parte de zero (o `saldo_final` é o acumulado de entradas menos saídas), o resumo
  não afirma falta, e `falta` = 0 e `primeira_negativa` = null.
- Oportunidades: `falta_de_caixa` (natureza `risco`, valor = falta) quando a previsão fica no vermelho; só no mês atual.
- Agente: ferramenta `prever_caixa`; sem IA, "vai faltar caixa?" é respondida pelo motor (`passo` `prever_caixa`,
  `origem: "motor"`), também no modo navegador (operações `caixa_13_semanas` e `responder_caixa`).

## Resultado por dia, semana, quinzena e mês
- `GET /api/clientes/:id/resultado-por-dia?competencia=&periodo=dia|semana|quinzena|mes` (também o papel cliente) →
  `{competencia, periodo, previa, situacao: "completo"|"em_curso"|"faltam_dados", dado_ate, fontes: [{nome, tipo, alimenta:
  "resultado"|"extrato"|"notas", ate, dias_atras}], total: VALORES, acumulado_ate_o_dado, periodos: [{inicio, fim, estado:
  "com_dado"|"sem_lancamento"|"parcial"|"previsto", dias_com_dado, dias_previstos, ...VALORES, acumulado, passos}],
  projecao: {resultado, minimo, maximo, erro_mediano, sem_faixa, testes: [{competencia, dia, projetado, realizado, erro}]} | null,
  sem_projecao, equilibrio: {estado: "ja_se_pagou"|"previsto"|"nao_se_paga"|"sem_base", data, falta_vender, a_cobrir, texto, passos},
  mudanca: {data, data_anterior, acumulado_anterior, acumulado, projecao_anterior, projecao, variacao, causas: [{rotulo, efeito}],
  lancamentos: [{descricao, conta, tipo, valor}]} | null, custos_fixos: [{conta, estado: "chegou"|"parcial"|"previsto"|"nao_chegou",
  previsto, lancado, usado}], fora_do_padrao: [{conta, data, valor, motivo}], contas: [{chave, titulo, valor, passos, premissas}],
  avisos}`. `VALORES` = `receita, custo_variavel, custo_fixo, fora_do_padrao, imposto, resultado`. Valores em reais.
- Σ `periodos` == `total`, ao centavo. Mês completo: `total.resultado` == resultado da DRE. Mês em curso: `total` é a projeção e os
  dias depois de `dado_ate` são previstos. Sem 2 meses anteriores: só o lançado, até `dado_ate`, com o motivo em `sem_projecao`.
- `contas[].chave`: `acumulado` (a conta de `acumulado_ate_o_dado`), `receita`, `custo_variavel`, `imposto`, `custo_fixo`, `fora_do_padrao`
  e `resultado`. `equilibrio.passos` é a conta de `falta_vender`.
- `minimo`, `maximo` e `erro_mediano` são null quando não há 3 testes (`sem_faixa` diz por quê). `mudanca` só existe com projeção.
- `previa` só é false no mês aprovado cujo resultado ainda é o da base. Sem `competencia`: o último mês com lançamento, inclusive o
  em curso; sem `periodo`: dia. Semana = segunda a domingo, cortada no mês; quinzena = 1 a 15 e 16 ao fim.
- 400 com período ou competência inválidos ou mês que não começou; 404 sem lançamentos. Calculado em `motor::diario::montar`.

## Comparação com empresas do mesmo CNAE
- `GET /api/clientes/:id/benchmark` (também o papel cliente) → `{cnae, cnae_formatado, de, ate, rede, nivel:
  "subclasse"|"classe"|"grupo"|"divisao"|null, codigo, empresas, composicao: {carteira, rede, referencia},
  receita_media_mensal, meses, indicadores: [{chave, rotulo, empresa, mediana, p25, p75, melhor_quando: "maior"|"menor",
  supera, impacto_mensal, frase, passos}], resumo, premissas}`. Frações (0.12 = 12%). 404 se o cliente não existe.
- `PUT /api/clientes/:id/cnae` `{cnae}` (escritório) → o mesmo; 7 dígitos com ou sem pontuação, vazio apaga; 400 se inválido.
- Calculado em `motor::benchmark::comparar` sobre os totais da DRE dos 12 meses até a última competência com receita:
  margem bruta, despesas operacionais, despesas financeiras e margem líquida = Σ conta ÷ Σ receita bruta (razão das somas).
  Grupo = nível de CNAE mais específico com pelo menos 5 outras empresas com 6 meses ou mais. Entram as da carteira do
  escritório; as de outros escritórios só se os dois participam da rede (`benchmark_rede` em `/api/escritorio/configuracao`,
  só o sócio muda) e a base de referência (`benchmark_referencia`; na demo, 8 empresas fictícias por CNAE, marcadas como
  `referencia`). Empresas de fora da carteira entram todas ou nenhuma (5 ou mais), para não dar para deduzir uma empresa
  alheia. Só saem mediana e quartis (interpolação linear); nada identifica uma empresa.
  `impacto_mensal` = (indicador − mediana) × receita média mensal, só quando a empresa está pior que a mediana.
- Agente e MCP: ferramenta `comparar_cnae`.

## Servidor MCP (usar a Ledvia no Claude Code e em outros clientes MCP)
Transporte Streamable HTTP, só JSON (sem fluxo SSE e sem sessão). Autenticação por chave pessoal; a chave age como o
usuário dono (escritório todo, ou só a empresa no acesso de cliente) e só lê.
- `GET /api/tokens-api` → `[{id, nome, prefixo, criado_em, ultimo_uso}]` (chaves ativas do próprio usuário)
- `POST /api/tokens-api` `{nome}` → o mesmo + `chave` (`ldv_` + 64 hex), mostrada só agora; o banco guarda o SHA-256.
  400 se nome vazio ou com mais de 60 caracteres, ou com 10 chaves ativas
- `DELETE /api/tokens-api/:id` → 204; revoga na hora (404 se não é sua)
- `POST /mcp` com `Authorization: Bearer ldv_…`, uma mensagem JSON-RPC 2.0 por pedido: `initialize` (versões
  2025-11-25, 2025-06-18, 2025-03-26 e 2024-11-05), `ping`, `tools/list`, `tools/call`; notificações → 202.
  401 sem chave válida (o token de sessão do site não serve aqui, e a chave não abre `/api`); 403 se o cabeçalho
  `Origin` não for o próprio host. `GET`/`DELETE /mcp` → 405
- Ferramentas: `listar_clientes` + as de leitura do assistente (`consultar_sql`, `calcular_fechamento`, `analisar_fpa`,
  `calcular`, `prever_caixa`, `comparar_cnae`, `explicar_variacao`, `verificar_qualidade`, `listar_fontes`, `estimar_das`,
  `simular_cenario`), com os mesmos esquemas; as `propor_*` ficam de fora. Resultado: `{content: [{type: "text", text:
  JSON do motor}], isError}`. Resultado com número de mês que o contador não
  aprovou traz `aviso_previa` ("Prévia: …"). Cada chamada vai para a auditoria como `POST /mcp/<ferramenta>`
- Conectar: `claude mcp add --transport http ledvia https://SEU-HOST/mcp --header "Authorization: Bearer ldv_…"`

## Memória do escritório (anotações)
Anotação = `{id, cliente_id, cliente, competencia, conta, texto, nao_recorrente, autor, criada_em}`; `conta` vazio = o mês
todo. Uma por cliente, mês e conta (gravar de novo substitui). Só o escritório; o cliente não vê, e a IA não lê pelo SQL.
- `POST /api/clientes/:id/anotacoes` `{competencia, conta?, texto, nao_recorrente?}` → anotação. 400 se texto vazio,
  mais de 1.000 caracteres ou `nao_recorrente` sem conta
- `DELETE /api/clientes/:id/anotacoes/:anotacao` → 204 (404 se não existe)
- `GET /api/memoria?busca=` → anotações dos clientes visíveis, mais recentes primeiro (busca em texto, conta e cliente)
- IA: a ferramenta `explicar_variacao` (escritório) e a explicação do fechamento recebem as anotações como contexto
- `GET /api/clientes/:id/simples?competencia=&folha=` → `{rbt12, meses_base, faixa, anexo_configurado, anexo_aplicado,
  aliquota_nominal, parcela_deduzir, aliquota_efetiva, receita_mes (já sem as devoluções), devolucoes_mes, das_estimado, fator_r, passos, avisos}`;
  400 se o anexo não foi informado ou se o RBT12 passa de R$ 4,8 milhões. `fator_r` = `{folha_12m, razao, centesimos,
  categorias_folha, informada}`: `razao` tem quatro casas (0,2799) e `centesimos`, cortado sem arredondar (27), decide o anexo
- `GET /api/clientes/:id/simples/separado?competencia=` (escritório) → `null` sem nota com itens, ou `{mes, historico}`, em
  centavos: `mes` = `{classes: [{rotulo, anexo, receita_centavos, cheio_centavos, fora: [{tributo, centavos, quem_devolve}],
  das_centavos}], cheio_centavos, fora_centavos, separado_centavos, conferir, lancado_centavos, situacao (nada_a_separar |
  sem_das_lancado | guia_sem_mes | ja_separado | pago_a_mais | das_nao_bate), a_mais_centavos, passos, avisos}`; `historico` = os meses com nota nos cinco
  anos até a competência, `a_mais_centavos`, `por_tributo` e `meses_guia_sem_mes`. `guia_sem_mes`: a descrição da guia não diz o mês de
  apuração; `lancado_centavos` mostra o valor, mas `a_mais_centavos` é 0
- `GET /api/clientes/:id/notas?competencia=` (escritório) → notas × receita lançada: `{competencia, meses, resumo, fora,
  compras_centavos, notas, lancamentos}`. `resumo.conta` soma `diferenca_centavos` ao centavo
- `POST /api/clientes/:id/arquivos` aceita vários campos `arquivo` quando são XML de notas, ou um `.zip` (até 60 MB por envio)
- `GET /api/clientes/:id/presumido?competencia=` → `{opcoes: [{chave, rotulo, presuncao_irpj_pontos, presuncao_csll_pontos}],
  atividades: [{atividade, parte_pontos}], estimativa | null, lancado | null}`, em centavos; `pontos` = centésimos de ponto
  percentual (3200 = 32%, 10000 = 100% da receita). `estimativa` (nula sem atividade informada) = `{competencia, trimestre, periodo,
  completo, receita_centavos, outras_receitas_centavos, atividades: [{atividade, rotulo, receita_centavos, presuncao_*_pontos,
  base_*_centavos}], irpj e csll: {base_centavos, imposto_centavos, adicional_centavos, ajuste_centavos, total_centavos,
  retido_centavos, a_pagar_centavos}, meses: [{competencia, receita_centavos, tributo ("PIS/Cofins" | "CBS"), centavos | null,
  retido_centavos, a_pagar_centavos | null, iss_centavos | null}], total_centavos (federais devidos, antes das retenções e sem
  ISS), retido: {irpj_centavos, csll_centavos, pis_cofins_centavos, iss_centavos}, iss_centavos | null (com a `iss_pontos` da
  comparação de regimes), a_pagar_centavos (o que vai nas guias), blocos: [{titulo,
  passos}], premissas, avisos}`, do início do trimestre até a competência; `completo` = o último mês do trimestre já
  terminou. `lancado` = `{irpj_csll_centavos,
  pis_cofins_cbs_centavos, contas}`, os impostos já lançados no mesmo período; o papel cliente recebe `null`
- `GET /api/clientes/:id/mei?competencia=` → `{opcoes: [{chave, rotulo, inss_pontos, icms, iss}], atividade | null,
  estimativa | null}`. `estimativa` = `{competencia, atividade, rotulo, inss_centavos, icms_centavos, iss_centavos, das_centavos,
  salario_minimo_centavos, vencimento, receita_ano_centavos, limite_centavos, meses_no_limite, situacao ("dentro" | "perto" |
  "ate20" | "acima20"), excesso_centavos, das_excesso_centavos | null, projecao_ano_centavos, dasn: {ano, prazo,
  receita_centavos, das_do_ano_centavos, multa_um_mes_centavos}, blocos, avisos, premissas}`. O limite usa a `data_abertura`
  do cadastro (regras 60 a 62)
- `PUT /api/clientes/:id/tributacao` (escritório) `{anexo_simples: "I".."V"|null, fator_r}` → 204. Com `atividade_mei`
  (`comercio_industria | servicos | comercio_servicos | transportador_cargas`, ou `""` para apagar), só ela muda. Com
  `atividades_presumido: [{atividade, parte_pontos}]`, só as atividades do Lucro Presumido mudam (lista vazia = não informado;
  400 se repetir, for desconhecida ou não somar 10000). Com `comparacao_regimes: {anexo, fator_r, iss_pontos, icms_pontos,
  ipi_pontos, rat_pontos, terceiros_pontos, salarios_mes_centavos, pro_labore_mes_centavos, cprb_pontos, suposicao}` (e, se quiser,
  `atividades_presumido` junto), só esses dados mudam; campo ausente ou nulo = não informado, que é diferente de zero.
  `cprb_pontos` = desoneração da folha: a alíquota antiga da CPRB (100, 150, 200, 250, 300 ou 450; 400 com outro valor),
  0 = a empresa não está na desoneração, nulo = não informado (a conta usa 20%)
- `GET /api/clientes/:id/comparar-regimes?competencia=` (escritório) → Simples Nacional × Lucro Presumido em até 12 meses
  terminados até a competência: `{no_simples, opcoes, atividades, informado, achados: {salarios_mes_centavos,
  pro_labore_mes_centavos, contas_da_folha, iss_centavos, icms_centavos}, campos: ["iss" | "icms" | "ipi" | "desoneracao"], comparacao, opcao: {ate,
  vale_em, texto}}`. `comparacao` = `{de, ate, meses, janela, receita_centavos, situacao, conclusao, motivos, faltam: [{campo,
  texto}], virada, linhas: [{tributo, simples_centavos | null, presumido_centavos | null}], simples_centavos | null,
  presumido_centavos | null, diferenca_centavos | null (Presumido − Simples), com_cbs | null, blocos: [{titulo, passos}], premissas,
  nao_entra, avisos}`. `situacao`: `simples` ou `presumido` (custa menos), `a_confirmar` (os motivos vêm em `motivos`),
  `falta_informar` (sem vencedor; o que falta em `faltam`) ou `sem_simples` (receita acima do limite). 400 se não há mês
  terminado com lançamentos
- `POST /api/clientes/:id/simulacao` `{competencia?, cenario: {receita_pct?, custos_acompanham_receita?, ajustes: [{grupo, pct?, valor?}]}}`
  → `{linhas: [{grupo, rotulo, base, simulado, diferenca}], resultado_base, resultado_simulado, margem_base, margem_simulada,
  ponto_equilibrio, das_base, das_simulado, premissas}`
- Agente: ferramentas `estimar_das`, `simular_cenario` e `explicar_variacao` chamam as mesmas funções (a IA pede, o motor calcula)

## Pedidos de pendência ao cliente
- `GET /api/clientes/:id/pedidos/rascunho` (escritório) → `{assunto, corpo, itens: [{tipo: "movimento"|"lancamento", ref_id,
  data, descricao, valor}], resolvidas_pelo_escritorio}` — só o que depende do cliente (itens com sugestão ficam fora)
- `POST /api/clientes/:id/pedidos` `{assunto, corpo, itens}` → 201 `Pedido` (rascunho)
- `POST .../pedidos/:p/enviar` → `Pedido`: cria o link de resposta (sem login, 30 dias) e põe na caixa de saída um
  e-mail por acesso de cliente ativo e, com a API do WhatsApp e o número da empresa, uma mensagem de WhatsApp
  (`avisos` = quantas). Sem nenhum dos dois, fica enviado e o escritório manda o link pelo atalho ·
  `POST .../pedidos/:p/resolver` · `POST .../pedidos/:p/descartar` (só rascunho)
- `GET /api/clientes/:id/pedidos` → lista (o cliente vê só enviados) · `POST .../pedidos/:p/resposta` `{resposta}` (cliente)
- `Pedido = {id, status: "rascunho"|"enviado"|"respondido"|"resolvido"|"cancelado", assunto, corpo, itens, avisos, resposta,
  lembretes, valor: {total, respondido, faltando, itens, itens_respondidos, itens_faltando}, respostas: [{id, tipo, ref_id,
  texto, anexo_nome, anexo_tipo, canal: "link"|"portal"|"whatsapp", criada_em}], link?, whatsapp_url?}`. `valor` é a soma
  dos itens em módulo, ao centavo; um item conta como respondido com texto ou anexo. `link` e `whatsapp_url`
  (wa.me com a mensagem pronta) só para o escritório
- `GET`/`PUT /api/clientes/:id/whatsapp` `{whatsapp}` → `{whatsapp, api_configurada}`; o número é normalizado
  (`(11) 98765-4321` → `5511987654321`; outro país com `+`). 409 se inválido
- `POST .../pedidos/:p/lembrar` → `{texto, whatsapp_url, enfileirado}` (o que ainda falta; na fila do WhatsApp se houver
  API e número). Automático com a API: pedido sem nenhuma resposta, a cada 3 dias, no máximo 2
- `GET .../pedidos/:p/respostas/:r/anexo` → o arquivo (escritório)
- Público, sem login (o token é a credencial; vale até encerrar ou expirar): `GET /api/publico/pedidos/:token` →
  `{cliente, escritorio, assunto, status, itens, respostas, valor, validade}` · `POST /api/publico/pedidos/:token/respostas`
  multipart `tipo`, `ref_id` (um ou vários: itens iguais respondidos juntos), `texto`, `arquivo?` (JPG, PNG, WEBP, HEIC
  ou PDF, até 10 MB) → o mesmo. Página: `/r/:token`
- Webhook da Meta: `GET /api/publico/whatsapp` (verificação com `WHATSAPP_VERIFY_TOKEN`) · `POST` (assinatura
  `X-Hub-Signature-256` com `WHATSAPP_APP_SECRET`, senão 401). Texto, foto e documento vão para o pedido aberto mais
  recente do número (o 9 do celular é opcional), sem duplicar a mesma mensagem; o cliente recebe "Recebido" com o
  que ainda falta. Número sem pedido aberto: nada é guardado

## Obrigações do mês e guias (L2)

- `GET /api/obrigacoes?mes=AAAA-MM` (escritório): o calendário do mês de vencimento da carteira visível, com a
  situação de cada guia (`a_gerar | enviada | aberta | paga`), `atrasada`, responsável, valor, `aberta_em`
  e o atalho `whatsapp_url` (wa.me com o texto pronto; sem telefone, o WhatsApp pede o contato).
- `PUT /api/clientes/{id}/obrigacoes/perfil` `{tem_folha, tem_parcelamento}`.
- `PUT /api/clientes/{id}/obrigacoes/responsavel` `{chave, competencia, vencimento, responsavel_id}`.
- `POST /api/clientes/{id}/guias` (multipart: `chave`, `competencia`, `vencimento`, `vencimento_guia?`, `valor?`,
  `arquivo` PDF até 10 MB): publica no portal e põe um e-mail por acesso do cliente na caixa de saída.
- `POST /api/clientes/{id}/guias/{guia}/paga` `{paga}`.
- `GET /api/clientes/{id}/guias` (também o cliente): guias enviadas.
- `GET /api/clientes/{id}/guias/{guia}/arquivo` (também o cliente): o PDF; aberto pelo cliente, grava `aberta_em`
  (a primeira) e soma `aberturas`.

## Extrato por e-mail encaminhado (L5)

Como ligar o provedor de e-mail: `docs/email-extrato.md`.

- `POST /api/publico/email/extrato` (sem login): a mensagem crua (MIME) no corpo, até 40 MB, com o segredo
  `EMAIL_ENTRADA_SEGREDO` (24 caracteres ou mais) em `X-Ledvia-Segredo` ou `Authorization: Bearer`. Sem a variável: 503;
  segredo errado: 401; destinatário (`X-Ledvia-Destinatario` ou `To`/`Cc`, `extrato+<token>@…`) de cliente nenhum: 404.
  → `{mensagem_id, situacao: importada|quarentena|sem_anexo|repetida, motivo, anexos: [{nome, situacao, motivo}]}`.
  Anexo: `importado` (OFX pelo pipeline), `em_revisao` (CSV/XLSX na leitura de planilha), `pendencia` (PDF no
  checklist), `repetido`, `recusado`, `erro`; na quarentena, `aguardando`. Cada entrega vai para a auditoria (`EMAIL`).
- `GET /api/clientes/{id}/email-entrada` (escritório) → `{ligado, dominio_configurado, endereco, parte_local, remetentes,
  mensagens, limites}` · `POST .../email-entrada/trocar` (o endereço antigo para de receber).
- `POST .../email-entrada/remetentes` `{email}` · `DELETE .../email-entrada/remetentes/{id}`.
- `POST .../email-entrada/mensagens/{m}/aprovar` `{lembrar_remetente?}` (importa os anexos da quarentena pelo mesmo
  caminho) · `POST .../mensagens/{m}/recusar`. Mensagem já decidida: 409.

## Resumo da folha (L7)

- `POST /api/clientes/{id}/folha/previa` (multipart `competencia` AAAA-MM, `arquivo` CSV ou XLSX até 10 MB): nada grava.
  → `{arquivo_id, nome, competencia, competencia_no_arquivo, mapeamento, cabecalho, estrutura: memoria|regras|escolhida,
  funcionarios, total_do_arquivo, descartes, conferencias, totais, titulos, total_titulos, avisos, pode_lancar,
  ja_lancada}`. Valores em centavos; cada título com `debito`, `credito`, `vencimento`, `conta` e `regra`.
- `POST .../folha/reler` `{arquivo_id, competencia, mapeamento?}` → a mesma prévia, do arquivo guardado.
- `POST .../folha/lancar` `{arquivo_id, competencia, mapeamento?}` → `{folha, ingestao}`: refaz as contas do arquivo,
  só com a folha conferida; lançar de novo o mês substitui. Mês aprovado: 400.
- `GET /api/clientes/{id}/folha` → as folhas lançadas.
