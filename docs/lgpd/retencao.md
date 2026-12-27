# Política de retenção e exclusão — MINUTA

> **MINUTA — revisar com advogado.** Os prazos marcados com ✓ já são aplicados pelo sistema;
> os demais exigem rotina a implementar ou decisão.

| Dado | Prazo | Como |
|---|---|---|
| Sessão de login | 12 horas ✓ | apagada automaticamente após vencer |
| Convite / redefinição de senha | 72 h / 60 min ✓ | token apagado após vencer ou ser usado; link removido do e-mail registrado após o envio |
| Dados de uma empresa cliente | enquanto o Escritório mantiver a empresa | exclusão pelo sócio, com o nome digitado para confirmar ✓ (ver "Depois de excluir uma empresa") |
| Camada bruta: versões substituídas de um registro (payload como veio da fonte) | 5 anos ✓ (`RETENCAO_BRUTO_ANOS`, mínimo 5) [validar com advogado e especialista fiscal: prazo de revisão do Fisco, CTN arts. 150 §4º e 173] | rotina diária; conta da chegada da versão que a substituiu; a versão atual e as usadas pela camada padronizada ficam enquanto a empresa existir; cada execução registrada em `retencao_execucoes` |
| Arquivos originais enviados (planilhas, extratos) | enquanto alimentarem alguma empresa ✓ | fora do banco (`ARQUIVOS_URL` ou o bucket da réplica, prefixo `arquivos-originais`); excluir a empresa apaga os que a alimentavam, **inclusive os que também traziam dados de outra** (a tela avisa quais antes), e os enviados há mais de um dia que não alimentam empresa nenhuma. Se o armazenamento falhar na hora, o arquivo sai na limpeza ao iniciar o servidor. [Se o bucket tiver versionamento, definir regra de expiração das versões antigas] |
| Nome e logo do Escritório no relatório | enquanto o Escritório mantiver a conta ✓ | não é dado da empresa cliente: não sai na exportação dela nem é apagado com ela; o sócio troca ou remove quando quiser, e excluir o Escritório apaga junto. Metadados da imagem (local, autor) são retirados ao enviar |
| Backups | 14 dias ✓ (configurável) | réplica fora do servidor (Litestream: uma cópia completa por dia, guardada por 14 dias, `deploy/litestream.yml`) e cópias locais (últimas 14); um dado excluído some dos backups quando a cópia mais antiga sai do rodízio |
| Trilha de auditoria (alterações, exportações, perguntas ao assistente e consultas por chave; leituras de tela não entram) | [5 anos] | rotina de expurgo a implementar |
| Registro de uso da IA (tokens) | [12 meses] | rotina de expurgo a implementar |
| E-mails e avisos registrados | [12 meses] | rotina de expurgo a implementar |
| Após o fim do contrato | [90 dias] para exportação, depois exclusão | exclusão de todas as empresas do Escritório |

## Depois de excluir uma empresa

**Sai do banco e do armazenamento de arquivos:** cadastro, fontes e credenciais, dado bruto, lançamentos, extratos, notas,
fechamentos, ajustes, papéis de trabalho, checklist, propostas, pedidos e respostas, avisos, conversas, acessos das pessoas da
empresa, arquivos originais e importações.

**Do que é do escritório inteiro:**
- *Conversas do assistente sem empresa escolhida*: **saem todas as do escritório**, não só as que dizem o nome. Uma resposta como
  "quem mais atrasou deve R$ 9 mil" fala da empresa sem dizer qual é, e não há como separar com certeza. Nenhuma tela mostra
  conversas antigas, então o escritório não perde nada que use.
- *Lotes de fechamento e preparos do mês*: sai a linha da empresa; as das outras ficam.
- *E-mails de sistema que citam a empresa*: saem inteiros.
- *Rotinas, checklist padrão, leituras de planilha, ocorrências do piloto*: o nome e o CNPJ viram `[empresa excluída]`.
  Rotina que era só da empresa sai.

**Fica, e por quê:**
- *Auditoria*: quem fez (da equipe), quando, qual ação e o **número interno** da empresa, para provar que a exclusão aconteceu e
  quem pediu. Sem nome, CNPJ, e-mail das pessoas da empresa nem o detalhe do que mudou.
- *Uso da IA e piloto*: tokens, custo e contagem de ocorrências, sem ligação com a empresa, porque são a conta do escritório.
- *Dado de outra empresa que cita esta* (uma venda entre as duas, por exemplo): é da outra e não é tocado. Vale também para
  as anotações do contador na outra empresa e para o nome do arquivo que trouxe as duas, que fica como origem do dado da outra.
- *Cópias de segurança*: até a mais antiga sair do rodízio (14 dias no padrão). Quem restaurar uma cópia precisa excluir de novo.
- *Fora do Ledvia*: o que já foi enviado à Anthropic, à Meta, ao provedor de e-mail e ao Sentry segue o prazo de cada um, e o
  arquivo que alguém baixou é de quem baixou.

Limites: o texto livre é procurado pelo nome (atual, antigos e o que a planilha usava) e pelo CNPJ. Apelido ("a padaria da
esquina") numa rotina do escritório não é achado. Com uma importação da empresa em andamento, a exclusão espera (o sistema avisa).

[Validar com advogado: o mínimo guardado na auditoria e o prazo; e se a obrigação fiscal de guarda impede excluir antes do prazo.]

Pedido de exclusão de titular (não da empresa inteira): o Escritório localiza o registro e o
corrige ou remove na fonte (ERP/planilha); a próxima sincronização reflete a mudança. [Avaliar
ferramenta de anonimização pontual.]
