# Política de retenção e exclusão — MINUTA

> **MINUTA — revisar com advogado.** Os prazos marcados com ✓ já são aplicados pelo sistema;
> os demais exigem rotina a implementar ou decisão.

| Dado | Prazo | Como |
|---|---|---|
| Sessão de login | 12 horas ✓ | apagada automaticamente após vencer |
| Convite / redefinição de senha | 72 h / 60 min ✓ | token apagado após vencer ou ser usado; link removido do e-mail registrado após o envio |
| Dados de uma empresa cliente | enquanto o Escritório mantiver a empresa | exclusão pelo Escritório (`DELETE /api/clientes/:id`) ✓ |
| Arquivos originais enviados (planilhas, extratos) | enquanto alimentarem alguma empresa ✓ | fora do banco (`ARQUIVOS_URL` ou o bucket da réplica, prefixo `arquivos-originais`); excluir a empresa apaga os que só ela usava, e o que sobrar sem uso sai na limpeza ao iniciar o servidor. [Se o bucket tiver versionamento, definir regra de expiração das versões antigas] |
| Backups | 14 dias ✓ (configurável) | réplica fora do servidor (Litestream: uma cópia completa por dia, guardada por 14 dias, `deploy/litestream.yml`) e cópias locais (últimas 14); um dado excluído some dos backups quando a cópia mais antiga sai do rodízio |
| Trilha de auditoria | [5 anos] | rotina de expurgo a implementar |
| Registro de uso da IA (tokens) | [12 meses] | rotina de expurgo a implementar |
| E-mails e avisos registrados | [12 meses] | rotina de expurgo a implementar |
| Após o fim do contrato | [90 dias] para exportação, depois exclusão | exclusão de todas as empresas do Escritório |

Pedido de exclusão de titular (não da empresa inteira): o Escritório localiza o registro e o
corrige ou remove na fonte (ERP/planilha); a próxima sincronização reflete a mudança. [Avaliar
ferramenta de anonimização pontual.]
