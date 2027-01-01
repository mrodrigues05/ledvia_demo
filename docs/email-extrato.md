# Extrato por e-mail encaminhado (L5): como ligar depois

Cada cliente tem um endereço próprio, `extrato+<código de 40 letras>@<domínio>`, na tela **Fontes** (botão copiar e
"trocar endereço"). O cliente encaminha o e-mail do banco para ele, e cada anexo entra pelo mesmo caminho do envio pela
tela. **Nada foi contratado nem criado**: falta escolher um provedor grátis e apontar o domínio. Até lá, a rota fica
desligada e a tela diz isso.

## O que a Ledvia já faz

- **Rota de entrada:** `POST /api/publico/email/extrato`, com a mensagem crua (MIME) no corpo.
- **Segredo:** `EMAIL_ENTRADA_SEGREDO` no ambiente do servidor, com **24 caracteres ou mais**. Vai no cabeçalho
  `X-Ledvia-Segredo` (ou `Authorization: Bearer …`). Sem a variável, a rota responde 503 e não lê nada. Segredo errado: 401.
- **Domínio:** `EMAIL_ENTRADA_DOMINIO` (ex.: `entrada.ledvia.com.br`). Sem ele, a tela mostra só a parte antes do `@`.
- **Destinatário:** o provedor manda o endereço do envelope em `X-Ledvia-Destinatario`; sem ele, vale o `To`/`Cc` da
  mensagem. Endereço que não é de cliente nenhum: 404, nada guardado.
- **Anexos aceitos:** OFX, CSV, XLSX e PDF. Até 10 anexos, 10 MB cada, 40 MB a mensagem. O tipo é conferido pelo conteúdo
  (ZIP disfarçado de CSV, executável com nome de PDF e XLSX com bomba de compressão são recusados), e nome com `/`, `\`
  ou `..` é recusado.
- **Caminho de cada anexo:** OFX vai para o pipeline, como o envio pela tela. CSV e XLSX passam pela leitura de planilha e
  ficam em Fontes para o contador revisar. PDF: ainda não há leitor. O arquivo fica guardado e entra uma pendência
  "Extrato em PDF recebido por e-mail, conferir" no checklist. Arquivo repetido não entra de novo.
- **Quem pode mandar:** gente do escritório, usuários do próprio cliente e remetentes aprovados na tela. Remetente
  desconhecido vai para a **quarentena**: nada é importado até alguém aprovar (com a opção "sempre aceitar deste
  remetente") ou recusar. Se o provedor marcar `spf=fail`, `dkim=fail` ou `dmarc=fail` em `Authentication-Results`, a
  mensagem também vai para a quarentena.
- **Auditoria:** cada entrega (método `EMAIL`) e cada decisão do escritório ficam registradas, com o resultado de cada anexo.
- **Reenvio:** a mesma `Message-ID` não entra duas vezes (o provedor pode reenviar quando não recebe resposta).

## Opção 1 (grátis): encaminhamento de e-mail do provedor de DNS com um "worker"

Serve quando o domínio está num provedor de DNS que tem roteamento de e-mail com função própria (o Cloudflare Email
Routing com Email Workers faz isso). Conferir o plano grátis e os limites no dia. Passos, para o fundador fazer:

1. Criar o subdomínio de entrada (ex.: `entrada.ledvia.com.br`) e ligar o roteamento de e-mail nele (o provedor cria os
   registros MX).
2. Regra "pegar tudo" (`*@entrada…`) mandando para o worker abaixo.
3. Guardar `LEDVIA_URL` e `LEDVIA_SEGREDO` como segredos do worker (nunca no código).
4. No servidor da Ledvia: `EMAIL_ENTRADA_SEGREDO` (o mesmo valor) e `EMAIL_ENTRADA_DOMINIO=entrada.ledvia.com.br`.

Rascunho do worker (não publicado):

```js
export default {
  async email(message, env) {
    const resposta = await fetch(`${env.LEDVIA_URL}/api/publico/email/extrato`, {
      method: "POST",
      headers: { "X-Ledvia-Segredo": env.LEDVIA_SEGREDO, "X-Ledvia-Destinatario": message.to, "Content-Type": "message/rfc822" },
      body: message.raw,
    });
    // 404: endereço que não existe mais (trocado na tela)
    if (resposta.status === 404) message.setReject("endereço desconhecido");
  },
};
```

## Opção 2 (grátis): caixa de e-mail comum lida por um script

Serve sem mexer no DNS: uma caixa dedicada que aceite "+" no endereço (ex.: `extrato+<código>@gmail.com` cai em
`extrato@gmail.com`). Nesse caso `EMAIL_ENTRADA_DOMINIO` é o domínio da caixa e o endereço da tela fica
`extrato+<código>@gmail.com`. Um script de tempos em tempos (cron) lê as mensagens novas por IMAP, com senha de app, e
faz o POST de cada uma:

```sh
curl -sS -X POST "$LEDVIA_URL/api/publico/email/extrato" \
  -H "X-Ledvia-Segredo: $EMAIL_ENTRADA_SEGREDO" -H "Content-Type: message/rfc822" \
  --data-binary @mensagem.eml
```

A caixa tem de ser só para isso, e o script marca como lida só a mensagem que recebeu resposta 200.

## Antes de ligar

- Gerar o segredo com pelo menos 32 caracteres aleatórios e guardar só no servidor e no provedor.
- Testar com um cliente fictício: mandar um OFX de exemplo (`dados/exemplos/extrato_exemplo.ofx`) de um e-mail do
  escritório e outro de um e-mail desconhecido (tem de cair na quarentena).
- Avisar o cliente: o endereço é pessoal dele; se vazar, "trocar endereço" na tela desliga o antigo na hora.
