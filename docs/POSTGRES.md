# Postgres: quando e como migrar

Hoje a Ledvia roda em **SQLite** (um arquivo, WAL, um pool de escrita e outro de leitura).
Medido com binário release: painel em 0,34 s com 1 milhão de lançamentos por cliente e a
carteira inteira em 0,4 s com 1,1 milhão no escritório (README, "Desempenho"). Para um
servidor só, isso aguenta os primeiros escritórios com folga.

## Quando migrar (gatilhos)

Migre quando acontecer **qualquer um** destes:

1. Precisar de **mais de um servidor de aplicação** (alta disponibilidade ou carga). SQLite é
   um arquivo local: dois servidores não compartilham o mesmo banco com segurança.
2. Escritas concorrentes começarem a esperar (`database is locked` nos logs, fila de
   importação parada atrás de uma gravação grande).
3. Exigência de cliente ou de auditoria por backup gerenciado com recuperação a um ponto no
   tempo (PITR), réplica de leitura ou criptografia gerenciada.
4. Banco passando de dezenas de GB (os arquivos originais das planilhas ficam no banco).

## O que já está pronto para isso

- **Dinheiro em centavos inteiros** (`BIGINT` no Postgres); nenhuma conta em ponto flutuante.
- **Fila de importação durável e segura com vários servidores**
  (`backend/src/importar.rs`, módulo `segundo_plano`). O estado fica na tabela
  `importacoes`. Cada execução arrenda o registro por 60 s com troca atômica no banco e
  renova a cada 20 s. Uma varredura a cada 30 s, em cada servidor, retoma o que ficou sem
  dono, até 3 tentativas. Gravar de novo é seguro porque o pipeline identifica cada linha
  pelo conteúdo. No Postgres, a varredura troca o `UPDATE ... WHERE` por
  `SELECT ... FOR UPDATE SKIP LOCKED`; o resto não muda.
- **Pool de leitura separado** (`pool_leitura`): no Postgres, vira a réplica de leitura.
- **Agendador desligável** (`AGENDADOR=desligado`): com vários servidores, só um agenda as
  sincronizações.

## Tamanho do trabalho (inventário do código atual)

| O quê | Quantidade | Troca |
|---|---|---|
| Migrações | 24 arquivos | uma migração base nova para o Postgres (não traduzir uma a uma) |
| Chamadas `sqlx::query*` | ~306 | placeholders `?` → `$1, $2…` |
| Referências a `SqlitePool` | 199 | `PgPool` (um apelido de tipo em `dados` concentra a troca) |
| `datetime('now', …)` / `date('now')` | 69 | `now()`, `now() - interval '7 days'` |
| Colunas de data como `TEXT` com padrão `datetime('now')` | 27 | `TIMESTAMPTZ DEFAULT now()` |
| `json_each` / `json_object` / `json_group_array` | 14 | `jsonb_array_elements_text`, `= ANY($1)`, `jsonb_build_object`, `jsonb_agg` |
| `substr(` | 29 | `substr`/`left` (quase igual; datas como texto `AAAA-MM-DD` passam a `to_char`) |
| `julianday` | 7 | subtração de datas |
| `group_concat` | 6 | `string_agg` |
| `INSERT OR …` | 4 | `ON CONFLICT DO NOTHING / DO UPDATE` |
| SQL montado em tempo de execução (`AssertSqlSafe`) | 22 | revisar um a um (nomes de coluna de lista fixa) |
| `BLOB` (arquivos originais) | 1 tabela | `BYTEA`; depois, armazenamento de objetos (S3/R2) com o hash no banco |
| Scripts de backup e restauração | 3 | `pg_dump` / `pg_restore` e o teste de restauração |

**Estimativa:** 6 a 8 dias de trabalho de uma pessoa, mais 2 a 3 dias de testes e ensaio de
migração dos dados. O risco maior está nas consultas com datas em texto e JSON. Os
cálculos ficam no motor em Rust e não mudam.

## Ordem sugerida

1. **Apelido de tipo** `dados::Banco` para o pool e `dados::Linha` para as linhas, usados
   no lugar de `SqlitePool` em todo o código. Muda nada no comportamento e deixa a troca
   num lugar só.
2. **Migração base do Postgres** (`dados/migrations-pg/0001_base.sql`) com o esquema final:
   `BIGINT GENERATED ALWAYS AS IDENTITY`, `TIMESTAMPTZ`, `DATE` nas competências,
   `JSONB`, `BYTEA`, os mesmos `CHECK` e índices.
3. **Traduzir as consultas** por arquivo, começando por `pipeline.rs`, `metricas.rs` e
   `agregados`. Rodar os testes de cada módulo contra um Postgres local (`sqlx::test` cria
   um banco por teste).
4. **Testes no Postgres na integração contínua** (serviço `postgres:17` no CI). Os mesmos
   testes de hoje, mais a avaliação de leitura e a de números.
5. **Migrar os dados** com `pgloader` (SQLite → Postgres) num ensaio com uma cópia. Depois,
   conferir contagens por tabela e os totais por cliente e mês: a soma em centavos tem de
   bater exata.
6. **Arquivos originais** para armazenamento de objetos, com `sha256` e caminho no banco.
7. **Virada**: congela as escritas (modo manutenção), migra, confere, aponta
   `DATABASE_URL`, libera. A volta é apontar de novo para o arquivo SQLite congelado.

## O que não muda

Motor de cálculo, fórmulas, verificador de números da IA, contrato da API e frontend.
