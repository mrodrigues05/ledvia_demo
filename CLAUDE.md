# Ledvia: regras para quem trabalha neste repositório

Produto de IA para escritórios de contabilidade. Rust (`motor`, `dados`, `backend`, `decisao`) e
React (`frontend`). Escreva em português do Brasil, em frases simples.

## Regras do produto
- **A IA não faz conta.** Todo número sai do código (de preferência do `motor`) e a tela mostra a conta.
- Cada função termina num valor em R$ ou numa decisão. Sem função de enfeite.
- Mês não aprovado pelo contador é **prévia**, em toda tela e em todo arquivo.
- O software não pode ficar lento: medir quando a mudança mexe em rota ou consulta.
- Regra fiscal ou contábil nova entra em `docs/piloto/regras-para-validar.md`.
- Visual: `docs/MARCA.md`. O teste `frontend/src/estilos.test.ts` barra o que foge do padrão.

## Limites
- Só ferramentas grátis. Nada que gaste dinheiro (API de IA inclusive) sem o ok do fundador.
- Não enviar mensagem, não publicar e não criar conta em nome de ninguém: deixar o rascunho pronto.
- Dados da demo são fictícios. Nunca inventar depoimento, cliente ou resultado.
- Nunca comitar segredo, contato do fundador, `.env`, `*.db`, `*.wasm` ou XML real de terceiros.
- Não editar migração existente: criar a próxima. Não reescrever histórico, nem forçar push.

## Como trabalhar
- As demandas estão em `docs/quadro/backlog.json`. Cada agente pega uma, numa branch própria.
- Começar pequeno: primeiro ver o que o mercado já tem pronto, depois a menor versão que prova o valor.
- Não rodar `cargo fmt`. Usar `CARGO_INCREMENTAL=0`. Buscar com `git grep` (a pasta `target/` é enorme).
- Pronto quer dizer: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` e,
  em `frontend/`, `npx tsc -b`, `npx vitest run` e `npm run build` passando, e a tela vista em claro,
  escuro e celular. Se algo não foi conferido, dizer.
- Entrega: o que mudou, o que foi testado, o que falta e o que depende do fundador.
