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
- **Auditoria**: toda ação autenticada fica registrada (usuário, método, caminho, cliente, status).
- **IA (suboperador)**: perguntas do chat e métricas do fechamento são enviadas à API da Anthropic
  para gerar texto. Os números são calculados pelo Ledvia; a IA só explica.
- **E-mail (suboperador)**: avisos e e-mails de conta saem pelo Resend (`RESEND_API_KEY`) ou pelo provedor em `EMAIL_WEBHOOK_URL`.
  Links de uso único são apagados do registro depois do envio.
- **Erros (suboperador)**: com `SENTRY_DSN`, erros técnicos vão ao Sentry sem corpo de requisição,
  usuário ou IP; e-mail, CPF/CNPJ, telefone, token e valores em R$ são trocados por marcadores antes
  do envio (`backend/src/observabilidade.rs`).
- **Cópia de segurança (suboperador)**: com o Cloudflare R2, banco e arquivos originais ficam num
  bucket privado. Ligue a criptografia do bucket e use um token com acesso só a ele.
- **Exportar** (`GET /api/clientes/:id/exportar`): todas as tabelas do cliente em JSON, sem segredos.
- **Excluir** (`DELETE /api/clientes/:id`): apaga o cliente e todas as camadas numa transação.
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
