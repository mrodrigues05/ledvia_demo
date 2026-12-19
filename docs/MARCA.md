# Ledvia — manual de marca e design system

Ledvia é a IA que fecha o mês dos clientes de escritórios contábeis. O nome vem de *ledger* (o livro-razão) + *via* (o caminho dos números até a decisão).

**Posicionamento visual:** fintech brasileira de primeira linha. Na mesma prateleira de Nubank, Itaú e iFood: **uma cor própria e saturada que vira a marca inteira**, sobre uma base neutra muito calma. Tudo o que não é ultramarino é tinta ou névoa.

## 1. Princípios

1. **Uma cor, usada com coragem.** O ultramarino aparece em grandes áreas (barra lateral, botão principal, número de destaque) e não espalhado em detalhes.
2. **O número é o herói.** Valores em peso 800 com espaçamento negativo. Rótulos são discretos e nunca competem com o valor.
3. **A IA tem um lugar próprio.** Tudo o que a IA escreve (resumo do fechamento, respostas, avisos) fica numa superfície de **tinta** (`--ia-superficie`). O contador sabe, sem ler, o que é dado e o que é interpretação.
4. **Calma antes de alerta.** Severidade se comunica pelo selo colorido, não pela área inteira. Uma página com cinco alertas não pode parecer em chamas.
5. **Nada de truques de IA genérica.** Sem degradês, emoji, brilho ou bordas laterais coloridas.

## 2. Nome e logotipo

- O nome se escreve **Ledvia** em texto corrido e **ledvia** (caixa baixa) só no logotipo.
- **Símbolo:** um "L" cuja base é o traço de total do livro-razão, mais um ponto, que é a IA acompanhando os números. Fica num ladrilho de cantos 10/34.
- **Versões:**
  - `public/marca/simbolo.svg`: ladrilho ultramarino, desenho branco. Use sobre fundos claros e escuros.
  - `public/marca/simbolo-branco.svg`: ladrilho branco, desenho ultramarino. Use **somente** sobre o ultramarino (barra lateral, capas).
  - No código use `<Simbolo>` e `<Assinatura>` de `frontend/src/components/Marca.tsx`. Nunca redesenhe o logo à mão.
- **Área de proteção:** em volta do símbolo, deixe livre ¼ da largura dele.
- **Tamanho mínimo:** 16 px para o símbolo e 24 px para a assinatura completa.
- **Não fazer:**
  - recolorir o símbolo fora das duas versões;
  - aplicar degradê, sombra ou contorno;
  - escrever "LEDVIA" em caixa alta;
  - separar o ponto do "L".

## 3. Cor

Os tokens ficam em `frontend/src/estilos.css`, em três camadas:

1. **Primitivos:** `--ultramar-*`, `--tinta-*`, `--nevoa-*`.
2. **Papéis:** `--pri`, `--texto`, `--ia-*` e os demais.
3. **Componentes.**

Componentes usam **só papéis**. Para mudar a marca, mude os primitivos.

**Primitivos**

| Token | Hex | Uso |
|---|---|---|
| `--ultramar-500` | `#3B2BF5` | **cor-assinatura**: barra lateral, botão principal, links, foco |
| `--ultramar-700` | `#2A1CC9` | hover do principal |
| `--ultramar-300` | `#A89EFF` | acento da IA sobre tinta |
| `--ultramar-100` / `050` | `#DCD8FF` / `#ECEBFF` | seleção, fundos suaves |
| `--tinta-900` | `#16142B` | texto, superfície da IA, card de destaque |
| `--nevoa-050` | `#F5F4FA` | fundo da aplicação |
| `--nevoa-700` / `600` | `#4E4B66` / `#6A6783` | texto secundário e terciário |

**Estado**

| Papel | Valor |
|---|---|
| bom | `#0E7A4F` |
| atenção | `#8A5A00` |
| crítico | `#C8243A` |

Estado nunca aparece só pela cor: vem sempre com ícone e rótulo.

**Proporção:** cerca de 70% névoa e branco, 20% ultramarino, 10% tinta.

**Contraste (WCAG AA verificado):**

| Par | Contraste |
|---|---|
| branco sobre ultramarino | 7,4:1 |
| texto-3 sobre fundo | 4,95:1 |
| acento da IA sobre tinta | 7,7:1 |
| borda de controle | 3,3:1 |

No tema escuro todos os pares ficam acima de 5:1 (bordas de controle a 3,3:1).

**Tema escuro:** é escolhido, não invertido.
- Fundo `#0E0D18`.
- Barra lateral em ultramarino profundo `#1F17A8`.
- Botão `#4B3DFF`.
- Texto da marca `#A49BFF`.
- O card de destaque passa de tinta para ultramarino.

## 4. Tipografia

- **Plus Jakarta Sans** (variável) é a voz inteira da marca. Os pacotes são `@fontsource-variable/plus-jakarta-sans` para a interface e `@fontsource/ibm-plex-mono` para SQL e código.

| Uso | Tamanho / peso | Espaçamento |
|---|---|---|
| Título de página (h1) | 30 / 800 | −0,035em |
| Título de relatório | 28 / 800 | −0,03em |
| Valor de KPI | 20–27 / 800, números tabulares | −0,03em |
| Título de cartão (h2) | 16 / 700 | — |
| Corpo | 14 / 400 | — |
| Rótulo de seção (h3) | 11,5 / 700, caixa alta | +0,07em |
| Rótulo de KPI | 12,5 / 550 | — |

- **Números sempre tabulares** (`font-variant-numeric: tabular-nums`).

## 5. Forma e espaço

| Elemento | Medida |
|---|---|
| Raio de cartões | `--raio` 18 px |
| Raio de blocos internos | `--raio-md` 12 px |
| Raio de campos | `--raio-sm` 10 px |
| Raio de botões e chips | pílula |
| Sombra | `--sombra`, uma elevação suave e única (sem bordas nos cartões) |
| Respiro da página | 32 / 36 px |
| Espaço entre cartões | 14–20 px |

## 6. Componentes-chave

- **Card de destaque:** o primeiro KPI de cada painel, em tinta (claro) ou ultramarino (escuro). Só um por tela.
- **Superfície da IA:** o resumo executivo do fechamento e o banner do sistema usam tinta, com rótulo em `--ia-acento`.
- **Totais:** linha de total com traço de 1,5 px em `--texto` acima. É a herança do livro-razão.
- **Alertas:** fundo neutro e selo de severidade colorido.

## 7. Voz

Português direto, de contador para contador. Use números com unidade e período ("R$ 13,3 mil em novembro") e diga a ação sugerida. Nunca use jargão de IA ("como modelo de linguagem…").

## 8. Exploração

As três direções avaliadas (Institucional, Assinatura e Grafite) estão em `design/direcoes/`. Foi escolhida a **Assinatura**. As telas finais nos dois temas estão em `design/telas/`.
