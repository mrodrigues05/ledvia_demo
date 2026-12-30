# Ledvia: manual de marca e design system "Claro quente"

Ledvia é a IA que fecha o mês dos clientes de escritórios contábeis. O nome vem de *ledger* (o livro-razão) + *via* (o caminho dos números até a decisão).

**Posicionamento visual:** papel quente e claro, cartões brancos, uma ação lima por tela. Calmo como um documento contábil bem-feito, atual como as ferramentas que o contador já usa. O contador assina o que sai daqui; a tela precisa parecer algo que se assina.

## 1. Princípios

1. **Primeiro o número, depois a conta, depois o texto.** Todo valor importante abre "Ver a conta".
2. **Cartão em vez de fio.** Cada assunto fica num cartão branco, com sombra suave, sobre o fundo off-white. Dentro dele, tabelas e fios finos organizam a leitura. Menos borda, mais espaço.
3. **Cor é problema.** Lima e verde são a marca, nunca "deu certo". O que está certo é neutro; só atenção e crítico têm cor, sempre com ícone e palavra.
4. **Uma ação principal por tela.** Ela responde "o que eu faço agora?".
5. **O que o cliente vê já foi aprovado.** Mês não revisado aparece com a palavra "prévia".
6. **Bastidor fica no bastidor.** Nome de tabela, tempo em milissegundos e caminho de arquivo não aparecem na tela.

## 2. Nome e logotipo

- O nome se escreve **Ledvia**, com L maiúsculo, também no logotipo (Geist, 600).
- **Símbolo:** um "L" sobre dois traços, o traço duplo com que se fecha o total de uma conta.
- **Arquivos:** `frontend/public/marca/simbolo.svg` (verde) e `simbolo-branco.svg` (branco, para fundo verde).
- **No código:** `<Simbolo>` e `<Assinatura>` de `frontend/src/components/Marca.tsx`. O desenho usa a cor do texto em volta.
- **Tamanho mínimo:** 16 px o símbolo, 24 px a assinatura. **Área livre:** ¼ da largura do símbolo.
- **Não fazer:** degradê, sombra, contorno, caixa alta, separar os traços do "L", usar o símbolo como ícone da IA.

## 3. Cor

Os tokens ficam em `frontend/src/estilos.css`, em três camadas: primitivos, papéis e componentes. **Componentes usam só papéis.**

| Papel | Claro | Escuro | Uso |
|---|---|---|---|
| `--pri` | `#B8F26A` (hover `#A6E553`) | igual | botão principal, sempre com texto escuro `#0C0A08` |
| `--pri-suave` | `#EEFBD9` | `#27321B` | linha atual, destaque leve |
| `--ligacao` | `#2F6A12` | `#B8F26A` | links, "Ver a conta", ícone do item ativo |
| `--fundo` | `#F9F8F5` | `#141210` | página |
| `--superficie` | `#FFFFFF` | `#1C1A17` | cartões, topo, janelas |
| `--superficie-2` | `#F4F3F1` | `#25221E` | item ativo do menu, alertas, campos de busca |
| `--borda` / `--borda-2` | `#E7E4DE` / `#D9D5CD` | `#34302A` / `#423D36` | fios e contorno de cartão |
| `--borda-forte` | `#8A847A` | `#857E73` | contorno de campo (3:1) |
| `--texto` / `-2` / `-3` | `#0C0A08` / `#47423B` / `#5F5A52` | `#F4F2EE` / `#D0CAC0` / `#ABA498` | texto |
| `--atencao` | `#8A5A00` sobre `#FDF3DC` | `#F0B45C` | precisa olhar |
| `--critico` | `#B42318` sobre `#FDECEA` | `#FF9086` | erro, prejuízo, atraso |

Topo e abas do cliente são claros (`--topo` branco); o item ativo ganha fundo suave e o ícone fica verde. A lima nunca leva texto branco nem vira cor de texto sobre claro.

O tema escuro é a versão quente do mesmo sistema (cinzas amarronzados, a lima continua sendo a ação), escolhida e não invertida. O contraste AA dos dois temas é conferido por teste. **Hoje o produto abre sempre no claro** (escolha do fundador, 30/12/2026); o escuro só vale com `data-tema="escuro"` no `<html>`.

Variação (↑ ↓) é neutra: custo que subiu junto com a venda não é problema. O que é problema aparece em Alertas.

## 4. Tipografia

- **Geist** (Geist Variable) em tudo: nome, títulos, texto e números. **IBM Plex Mono** só em fórmula e código. Sem fonte serifada.
- As fontes são servidas pelo próprio app (`@fontsource`), sem chamada externa.
- **Sete tamanhos** (`--letra-1` a `--letra-7`): 12, 13, 14, 16, 20, 28 e 44 px. O último só na capa do diagnóstico.
- **Três pesos:** 400, 500 e 600. Sem texto todo em maiúsculas.
- Os algarismos ficam alinhados com `font-variant-numeric: tabular-nums`, ligado na raiz de `estilos.css`. Não desligar.
- O número principal (Lucro do Meu mês, números do Painel) rola até o valor novo (`components/Valor.tsx`, NumberFlow), com os centavos menores. Com "reduzir movimento" ligado, ele não anima.
- Números sempre tabulares e alinhados à direita nas tabelas.

## 5. Forma e espaço

- Cantos por token: `--raio` 8 px (botão, campo), `--raio-2` 12 px (cartão, janela), `--raio-pilula` só em selo e chip. Valor solto acima de 4 px quebra o teste.
- Sombra suave `--sombra` em cartão e botão claro; `--sombra-alta` no que flutua (menu, janela).
- Ícones de traço do `lucide-react` (1,75 px) no menu e nas abas.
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

Até dezembro de 2026, os títulos usavam Source Serif 4 e o texto, IBM Plex Sans; depois veio a Figtree. Em dezembro de 2026 o visual "Livro-Razão" (verde-escuro `#0F4D3A`, topo verde, canto de 4 px, Figtree) deu lugar ao "Claro quente" (protótipo 1): fundo off-white, cartões brancos, ação lima e Geist. Os arquivos estáticos do símbolo (`simbolo.svg`) ainda usam o verde antigo.
