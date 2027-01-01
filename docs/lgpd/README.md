# LGPD: minutas e fatos técnicos

> **MINUTAS — revisar com advogado antes de publicar ou assinar.** Os textos jurídicos
> abaixo foram escritos a partir do que o sistema faz de fato (seção "Fatos técnicos"),
> para acelerar a revisão. Não são aconselhamento jurídico.

| Documento | Para quem | Arquivo |
|---|---|---|
| Termos de uso | escritório que contrata o Ledvia | [`termos-de-uso.md`](termos-de-uso.md) |
| Acordo de tratamento de dados (DPA) | escritório (e, por ele, as empresas clientes) | [`dpa.md`](dpa.md) |
| Política de retenção e exclusão | interna + anexo do DPA | [`retencao.md`](retencao.md) |
| Termo de participação no piloto | escritório do piloto (30 dias, sem custo) | [`termo-de-piloto.md`](termo-de-piloto.md) |

## Fatos técnicos (o que o código faz hoje)

- **Onde ficam os dados**: um banco SQLite por instalação (`/dados/ledvia.db` na imagem Docker),
  em camadas: bruto (registro como veio da fonte), padronizado e analítico.
- **Credenciais de ERP**: cifradas com ChaCha20-Poly1305 pela `CHAVE_CREDENCIAIS`; nunca saem numa exportação.
- **Senhas**: argon2id. Segundo fator TOTP com segredo cifrado. Bloqueio após 5 tentativas.
- **Isolamento**: cada escritório só enxerga os próprios clientes, inclusive no SQL gerado pela IA;
  o cliente final só enxerga a própria empresa.
- **Auditoria**: fica registrado (usuário, método, caminho, cliente, status, hora) o que altera dados, toda exportação,
  toda pergunta ao assistente, toda consulta por chave pessoal (`/mcp`) e a tentativa negada por falta de permissão.
  **Leituras de tela não são registradas**, nem login, nem a resposta enviada pelo link sem senha. A tela mostra as
  últimas 500 ações. Se a gravação do registro falhar, a ação segue e o erro vai ao registro técnico do servidor.
- **IA (suboperador)**: vão à API da Anthropic as perguntas do chat, as métricas do fechamento, o resultado das
  consultas que a pergunta pede e um trecho das planilhas enviadas. Na conversa do escritório todo, vai também a lista
  de nomes das empresas. Os números são calculados pelo Ledvia; a IA só explica.
- **WhatsApp (suboperador, quando ligado)**: com `WHATSAPP_TOKEN` e `WHATSAPP_PHONE_NUMBER_ID`, pedidos e lembretes saem
  pela API da Meta, com o número do destinatário e o texto (nome do escritório e da empresa, itens que faltam e o link).
  Com o webhook ligado, a resposta e a foto que a empresa manda chegam pela Meta e ficam no pedido. Sem essas
  variáveis, o sistema não envia nada à Meta: o botão só abre o WhatsApp de quem clicou, com a mensagem pronta.
- **Assistente de fora por chave pessoal (`/mcp`)**: o usuário pode ligar o próprio assistente de IA à sua conta. Ele só
  lê, só o que o usuário já vê, e o resultado de mês não aprovado vai marcado como prévia. O que esse assistente faz com
  o dado depois é do contrato do usuário com quem o fornece.
- **E-mail (suboperador)**: avisos e e-mails de conta saem pelo Resend (`RESEND_API_KEY`) ou pelo provedor em `EMAIL_WEBHOOK_URL`.
  Links de uso único são apagados do registro depois do envio.
- **Erros (suboperador)**: com `SENTRY_DSN`, erros técnicos vão ao Sentry sem corpo de requisição,
  usuário ou IP; e-mail, CPF/CNPJ, telefone, token e valores em R$ são trocados por marcadores antes
  do envio (`backend/src/observabilidade.rs`).
- **Cópia de segurança (suboperador)**: com o Cloudflare R2, banco e arquivos originais ficam num
  bucket privado. Ligue a criptografia do bucket e use um token com acesso só a ele.
- **Certificado digital A1 do cliente (notas direto do governo)**: o escritório envia o `.pfx` e a senha uma vez. O servidor
  guarda só a chave privada e a cadeia, cifradas com `CHAVE_CREDENCIAIS` (a senha do arquivo é descartada). Nada volta à
  tela além de titular, CNPJ e validade. Cada uso fica na auditoria (`USO` + serviço + para quê, com quem pediu ou
  "agendador"). O sócio ou a equipe podem remover; a exclusão da empresa apaga junto. O certificado só fala com os
  serviços oficiais (SEFAZ, Ambiente Nacional; NFS-e, Ambiente de Dados Nacional). Não sai na exportação.
- **Exportar** (`GET /api/clientes/:id/exportar`, só o sócio): um `.zip` com um JSON por tabela, os arquivos originais
  enviados e os comprovantes. Não saem senhas, credenciais, segundo fator, chaves nem links de acesso. Também não saem, e o
  LEIA-ME do `.zip` diz: as medições, os e-mails de sistema e a auditoria do escritório; e o **arquivo original que traz também dados de
  outra empresa** (só o nome dele é listado).
- **Excluir** (`DELETE /api/clientes/:id`, só o sócio; a tela pede para digitar o nome): apaga a empresa numa transação.
  O que sai e o que fica está em [`retencao.md`](retencao.md#depois-de-excluir-uma-empresa).
- **Migração da carteira** (`/importar-carteira`): a lista de clientes do sistema anterior é lida na hora e **não é guardada**.
  Entram no cadastro da empresa inscrições, município/UF, código no sistema anterior e o **contato do responsável (nome, e-mail
  e telefone), que é dado pessoal**: sai na exportação da empresa e é apagado com ela. Cada importação guarda, por empresa, os
  valores de antes e depois para desfazer (`carteira_importacao_clientes`, apagada com a empresa); do lote ficam só o nome do
  arquivo, quem importou e as contagens (o nome do arquivo e o da estrutura lembrada são limpos se citarem a empresa excluída).
- **Nenhuma tabela esquecida**: `dados/src/lgpd/inventario.rs` diz, tabela por tabela, se exporta e se apaga, com o motivo.
  Um teste lê o banco real e falha quando surge uma tabela sem essa decisão.
- **Backups**: `ledvia-backup` mantém as últimas N cópias (14 por padrão). **Um dado excluído continua
  nos backups até a cópia mais antiga sair do rodízio.**
- **Prazos automáticos**: sessão 12 h; convite 72 h; redefinição de senha 60 min; sessões e tokens
  vencidos são apagados a cada minuto.

## Pontos para o advogado decidir

1. Papel de cada parte: o escritório é controlador ou operador dos dados das empresas clientes?
   (O Ledvia, em ambos os casos, é operador do escritório.)
2. Base legal para o envio de dados à API de IA e se é preciso cláusula específica de
   transferência internacional (o processamento da Anthropic pode ocorrer fora do Brasil).
3. Prazo de guarda de documentos contábeis (obrigações fiscais) × direito de exclusão.
4. Prazo de notificação de incidente e canal do encarregado (DPO).
5. O que fica na auditoria depois de excluir uma empresa (quem, quando, ação e número interno) é aceitável, e por quanto tempo?
6. Meta (WhatsApp) como suboperadora: transferência internacional e a guarda das mensagens do lado dela, que a exclusão no
   Ledvia não alcança. O mesmo vale para o que já foi enviado à Anthropic, ao provedor de e-mail e ao Sentry.
7. Arquivo com dados de várias empresas: hoje ele é apagado quando qualquer uma delas é excluída. O escritório tem dever de
   guardar o original das outras?
8. Se é preciso registrar também as leituras (quem viu o quê). Hoje não são registradas.
9. Assistente de IA do próprio usuário ligado por chave (`/mcp`): quem responde por esse envio.
