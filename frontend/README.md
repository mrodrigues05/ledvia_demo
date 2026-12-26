# Ledvia — front-end

Vite + React 19 + TypeScript (strict) + react-router. CSS próprio (tema claro/escuro automático).

## Rodar

```bash
cd frontend
npm install
npm run dev          # http://localhost:5173 — proxy /api → http://localhost:8080
```

O back-end Rust precisa estar em `:8080` (veja `docs/contrato-api.md`). Para apontar para outro
endereço: `API_URL=http://localhost:9000 npm run dev`.

Sem back-end a interface abre normalmente e mostra mensagens de erro amigáveis.
Sem clientes cadastrados, a tela inicial começa pelo cadastro do cliente e oferece, no fim, **Carregar dados de demonstração** (`POST /api/demo`).

## Scripts

| comando | o que faz |
|---|---|
| `npm run dev` | servidor de desenvolvimento |
| `npm run build` | `tsc -b` (checagem de tipos) + build de produção em `dist/` |
| `npm test` | testes (vitest) do parser SSE e dos formatadores |
| `npm run preview` | serve o `dist/` |

## Estrutura

```
src/
  api.ts        cliente HTTP tipado + tipos espelhando o contrato
  sse.ts        parser SSE incremental (POST /api/chat lido via fetch + ReadableStream)
  format.ts     moeda, %, datas dd/mm/aaaa, competência "nov/2026", nomes das ferramentas
  estado.tsx    contexto: clientes, cliente selecionado (localStorage), saúde da API
  hooks.ts      useAssincrono (carregamento com descarte de respostas obsoletas)
  components/   Layout (barra lateral), BoasVindas, ui (badges, tabelas, modal...), ícones
  pages/        Painel, Assistente, Fechamento, Fontes
```

## Decisões

- `variacao_pct`, `margem` e `participacao` são tratados como **fração** (0,12 = 12%).
- O assistente envia o histórico só com texto (pergunta + resposta final de cada turno);
  os passos das ferramentas aparecem ao vivo, com SQL e tabela de resultado recolhíveis.
- "Todos os clientes (escritório)" envia `cliente_id: null` e vale só no Assistente.
- Sem `React.StrictMode`: o duplo efeito em dev abortaria o fluxo SSE.
