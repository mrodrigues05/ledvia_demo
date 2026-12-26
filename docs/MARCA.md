# Ledvia: manual de marca e design system "Livro-Razão"

Ledvia é a IA que fecha o mês dos clientes de escritórios contábeis. O nome vem de *ledger* (o livro-razão) + *via* (o caminho dos números até a decisão).

**Posicionamento visual:** um documento contábil bem-feito, não um painel de startup. O contador assina o que sai daqui; a tela precisa parecer algo que se assina.

## 1. Princípios

1. **Primeiro o número, depois a conta, depois o texto.** Todo valor importante abre "Ver a conta".
2. **Linha no lugar de caixa.** Tabelas e fios finos organizam a página. Caixa só para o que é clicável, editável ou interrompe a leitura.
3. **Cor é problema.** Verde é a marca, nunca "deu certo". O que está certo é neutro; só atenção e crítico têm cor, sempre com ícone e palavra.
4. **Uma ação principal por tela.** Ela responde "o que eu faço agora?".
5. **O que o cliente vê já foi aprovado.** Mês não revisado aparece com a palavra "prévia".
6. **Bastidor fica no bastidor.** Nome de tabela, tempo em milissegundos e caminho de arquivo não aparecem na tela.

## 2. Nome e logotipo

- O nome se escreve **Ledvia**, com L maiúsculo, também no logotipo (Figtree, 600).
- **Símbolo:** um "L" sobre dois traços, o traço duplo com que se fecha o total de uma conta.
- **Arquivos:** `frontend/public/marca/simbolo.svg` (verde) e `simbolo-branco.svg` (branco, para fundo verde).
- **No código:** `<Simbolo>` e `<Assinatura>` de `frontend/src/components/Marca.tsx`. O desenho usa a cor do texto em volta.
- **Tamanho mínimo:** 16 px o símbolo, 24 px a assinatura. **Área livre:** ¼ da largura do símbolo.
- **Não fazer:** degradê, sombra, contorno, caixa alta, separar os traços do "L", usar o símbolo como ícone da IA.

## 3. Cor

Os tokens ficam em `frontend/src/estilos.css`, em três camadas: primitivos, papéis e componentes. **Componentes usam só papéis.**

| Papel | Claro | Escuro | Uso |
|---|---|---|---|
| `--pri` | `#0F4D3A` | `#1F7A5C` | barra do topo, botão principal |
| `--ligacao` | `#0F4D3A` | `#8CCBB0` | links e "Ver a conta" |
| `--fundo` | `#FFFFFF` | `#121815` | página |
| `--superficie-2` | `#F6F7F6` | `#1B2420` | navegação do cliente, alertas |
| `--borda` | `#DDE1DE` | `#2E3A34` | fios |
| `--texto` / `-2` / `-3` | `#17201C` / `#46524C` / `#5C6962` | `#EEF2EF` / `#BCC8C1` / `#98A69F` | texto |
| `--atencao` | `#8A4B00` | `#F0B45C` | precisa olhar |
| `--critico` | `#B42318` | `#FF9086` | erro, prejuízo, atraso |

O tema escuro é escolhido, não invertido. O contraste AA dos dois temas é conferido por teste.

Variação (↑ ↓) é neutra: custo que subiu junto com a venda não é problema. O que é problema aparece em Alertas.

## 4. Tipografia

- **Figtree** em tudo: nome, títulos, texto e números. **IBM Plex Mono** só em fórmula e código. Sem fonte serifada.
- As fontes são servidas pelo próprio app (`@fontsource`), sem chamada externa.
- **Sete tamanhos** (`--letra-1` a `--letra-7`): 12, 13, 14, 16, 20, 28 e 44 px. O último só na capa do diagnóstico.
- **Três pesos:** 400, 500 e 600. Sem texto todo em maiúsculas.
- A Figtree só alinha os algarismos com `font-variant-numeric: tabular-nums`, ligado na raiz de `estilos.css`. Não desligar.
- Números sempre tabulares e alinhados à direita nas tabelas.

## 5. Forma e espaço

- Canto único de 4 px (`--raio`). Sem pílula.
- Sem sombra, exceto no que flutua (menu, janela).
- Sem borda lateral colorida.
- Total da conta leva **traço duplo**, a assinatura visual da marca.

## 6. Navegação

- **Escritório:** Carteira, Fechamentos, Oportunidades e Escritório no topo; dentro do cliente, Resumo, Fechamento, Impostos, Planejamento, Contabilidade e Documentos. A lista fica em `frontend/src/components/navegacao.ts`.
- **Cliente final:** Meu mês, Pagar, Pedidos e Perguntar; no celular, embaixo da tela.
- **Fechamento:** a fila "Para revisar" fica ao lado do mês aberto. Depois de aprovar, o botão leva ao próximo cliente.

## 7. Situação do fechamento

Forma e palavra, não só cor: círculo vazio "Não gerado", meio cheio "Para revisar", cheio "Revisado" (`components/Situacao.tsx`).

## 8. Voz

Português direto, de contador para contador. Número com unidade e período, e a ação sugerida. Para o dono da empresa, sem sigla: "Lucro de R$ 4.676,09", não "Resultado líquido do período". Nunca jargão de IA.

## 9. O que o teste garante

`frontend/src/estilos.test.ts` falha se aparecer tamanho, peso ou canto fora da escala, cor solta, borda lateral colorida, texto em maiúsculas ou contraste abaixo de AA.

## 10. Histórico

A identidade anterior (ultramarino, Plus Jakarta Sans, barra lateral) está em `design/direcoes/` e `design/telas/`, guardada só como registro.

Até dezembro de 2026, os títulos usavam Source Serif 4 e o texto, IBM Plex Sans. A troca pela Figtree aproxima a tela dos produtos do setor e baixa menos fonte.
