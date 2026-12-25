# Plano de lançamento

O código para o piloto está pronto (ver README, "Pré-lançamento"). O que falta depende de
**pessoas, contas e decisões de fora do código**. Este é o caminho, na ordem.

## 1. Destravar o que depende de terceiros (semanas 1–2)

| Item | Quem | O que fazer | Como saber que terminou |
|---|---|---|---|
| Chave da IA | fundador | criar conta no Console da Anthropic, `ant auth login` ou `ANTHROPIC_API_KEY` | `cargo run -p backend --bin avaliar` roda e passa (≥ 90%) |
| Contas reais de ERP | fundador + 1º escritório | conta sandbox/teste de **Omie**, **Conta Azul** e **Bling** (ou credencial de um cliente piloto, com autorização) | sincronização real sem erro e números batendo com o relatório do próprio ERP |
| Provedor de e-mail | fundador | escolher (Resend, Postmark, SES…), criar um endpoint que receba `{para, assunto, texto}` e apontar `EMAIL_WEBHOOK_URL` | convite e "esqueci a senha" chegam na caixa de entrada (não no spam): SPF/DKIM configurados |
| WhatsApp (opcional) | fundador | sem conta, o botão "Enviar pelo WhatsApp" já leva mensagem e link prontos. Para envio automático: conta na Cloud API da Meta, modelo `ledvia_pedido` aprovado (uma variável), webhook em `/api/publico/whatsapp` e as variáveis `WHATSAPP_*` | primeiro pedido enviado e respondido pelo WhatsApp de um cliente do piloto |
| Jurídico | advogado | revisar `docs/lgpd/` (termos, DPA, retenção) e responder os 4 pontos abertos | documentos assinados e publicados |
| Hospedagem | fundador | construir a imagem (`docker build`), subir com volume persistente, HTTPS e `CHAVE_CREDENCIAIS` guardada fora do servidor | `GET /api/saude` responde pelo domínio; réplica fora do servidor ligada (`LITESTREAM_REPLICA_URL`, bucket privado com SSE) e um **ensaio de restauração** feito a partir do bucket |

## 2. Piloto fechado (semanas 3–8): 2–3 escritórios

**Perfil**: escritórios de 3 a 15 pessoas, com clientes do Simples e Presumido que já usam Omie,
Conta Azul ou Bling (assim a coleta é automática desde o primeiro dia).

**Kit do piloto** em [`docs/piloto/`](piloto/README.md): proposta (PDF e página), roteiro da
primeira conversa, entrada da semana 1, regras para o contador validar, acompanhamento semanal
e decisão do dia 30. Termo do piloto em [`docs/lgpd/termo-de-piloto.md`](lgpd/termo-de-piloto.md).
Como atrair os escritórios (diagnóstico da carteira, calendário da reforma, preço por
cliente fechado): [`docs/ESTRATEGIA-COMERCIAL.md`](ESTRATEGIA-COMERCIAL.md).

**Roteiro com cada escritório**
1. Cadastro e segundo fator do sócio; convite da equipe.
2. Conectar 5 a 10 clientes (ERP + extrato OFX). Conferir com o escritório o primeiro fechamento
   de **um mês já fechado por eles**: os números do Ledvia têm de bater com os deles. Divergência
   = bug ou regra de mapeamento a ajustar (registrar cada uma).
3. Configurar o dia do fechamento automático e usar a fila por 2 ciclos mensais.
4. Ligar o portal para 1 ou 2 clientes finais (pedidos de pendência e fechamento revisado).

**O que medir** (já aparece em "Valor entregue" na Carteira e em `GET /api/operacao`)
| Métrica | Meta para seguir |
|---|---|
| Números divergentes do fechamento do escritório | 0 após os ajustes do 1º mês |
| Fechamentos aprovados sem editar o texto | ≥ 60% no 2º ciclo |
| Horas por fechamento (mês zero na página Piloto contra os minutos declarados na revisão; ajustar `MINUTOS_POUPADOS_POR_FECHAMENTO` com o resultado) | redução ≥ 40% (meta padrão da página Piloto) |
| Correções do verificador / fechamentos com IA | < 10% |
| Custo de IA por fechamento | conhecido e < 5% do preço por empresa |
| Fontes com erro por mais de 24 h | 0 (o sócio recebe alerta) |
| Escritório usaria se tivesse de pagar | sim, com preço dito |

**Ritual**: conversa de 30 min por semana com cada escritório; toda divergência numérica vira
teste automatizado antes de ser corrigida.

## 3. Critério para abrir (semana 9+)

Abrir o cadastro (`CADASTRO_ABERTO=1`) só quando: as metas acima estiverem batidas em pelo menos
2 escritórios, a avaliação com IA real passar em toda versão, o ensaio de restauração tiver sido
feito em produção e os documentos jurídicos estiverem publicados.

## 4. Riscos e respostas

| Risco | Resposta |
|---|---|
| Mapeamento de ERP real diferente da documentação | piloto com contas reais antes de abrir; teste por divergência |
| IA cita número errado | o verificador já barra; a avaliação real mede antes de cada versão |
| Estimativa de DAS confundida com a apuração oficial | rótulo "estimativa" e aviso do PGDAS-D na tela e no texto do agente |
| E-mail cai no spam | SPF/DKIM/DMARC no domínio antes do piloto |
| Perda de dados | réplica contínua fora do servidor (Litestream, 14 dias) + ensaio de restauração mensal (`scripts/testar-replica.sh` e um ensaio real a partir do bucket) |
| Escala além de SQLite | medir com `scripts/bench`; migrar para Postgres quando um servidor tiver mais de ~30 escritórios ou houver escrita concorrente pesada |
