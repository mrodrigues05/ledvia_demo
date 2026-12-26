# Acordo de tratamento de dados pessoais (DPA) — MINUTA

> **MINUTA — revisar com advogado.** Ver "Pontos para o advogado decidir" em `README.md`.

**1. Papéis.** O Escritório é [controlador | operador por conta das empresas clientes] dos dados
pessoais inseridos no Ledvia. O Ledvia atua como **operador** e trata os dados apenas conforme as
instruções do Escritório e estes termos.

**2. Dados tratados.** Dados de usuários (nome, e-mail, papel), dados financeiros das empresas
clientes e, dentro deles, dados pessoais de terceiros (nomes e documentos de clientes e
fornecedores, sócios, empregados citados em lançamentos).

**3. Finalidade.** Organizar dados contábeis e financeiros, calcular demonstrativos gerenciais,
gerar explicações e responder perguntas do Escritório e de seus clientes.

**4. Suboperadores.**
| Suboperador | Finalidade | Dados enviados |
|---|---|---|
| Anthropic (API de IA) | ler planilhas, redigir explicações e respostas | métricas do mês, perguntas, resultados de consultas da empresa em questão e um trecho das planilhas enviadas |
| Resend (e-mail) | enviar avisos e e-mails de conta | e-mail do destinatário, assunto e texto |
| Sentry (rastreamento de erros) | corrigir falhas do sistema | mensagem técnica do erro e a tela em que ocorreu, sem dados pessoais (e-mail, CPF/CNPJ, telefone e valores são removidos antes do envio) |
| Cloudflare (R2 e DNS) | cópia de segurança do banco e dos arquivos originais | todos, no bucket privado da cópia de segurança |
| [Hospedagem] | infraestrutura | todos (cifrados em trânsito; credenciais de ERP cifradas em repouso) |

O Ledvia avisará o Escritório com [30] dias de antecedência sobre novo suboperador.

**5. Segurança.** Isolamento por escritório; senhas com argon2id; segundo fator; credenciais de ERP
cifradas (ChaCha20-Poly1305); trilha de auditoria; backups com verificação de integridade.

**6. Direitos dos titulares.** O Ledvia oferece exportação e exclusão por empresa cliente e apoia o
Escritório no atendimento de pedidos em até [15] dias.

**7. Incidentes.** O Ledvia notificará o Escritório em até [48 horas] da ciência de incidente que
possa acarretar risco ou dano relevante, com natureza dos dados, titulares afetados e medidas tomadas.

**8. Término.** Ao fim do contrato, os dados são excluídos conforme a Política de Retenção,
salvo obrigação legal de guarda.
