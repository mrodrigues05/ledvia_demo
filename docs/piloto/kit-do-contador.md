# Kit do contador (demanda E2)

O contador do escritório piloto confere as regras que o código aplica, com o menor esforço possível:
uma planilha para marcar e um PDF de uma página que explica o pedido. Nada vai a cliente antes disso.

## Gerar

```sh
cargo run -p dados --bin kit_contador -- gerar pasta-de-saida
```

Saem `Ledvia-kit-do-contador.xlsx` e `Ledvia-kit-do-contador.pdf`. O comando diz quantas regras,
quantas perguntas de topo e o tempo estimado. Para gerar de novo sem perder o que o contador já
marcou: `... gerar pasta --manter planilha-devolvida.xlsx`.

A planilha é montada a partir de `docs/regras/regras.json` e desta pasta
(`regras-para-validar.md`, inclusive a conferência de 29/12/2026 e as correções de 30/12/2026),
embutidos na compilação: mudou o documento, o kit muda junto. Os exemplos em R$ saem das funções do
`motor`, com valores fictícios. Código: `dados/src/kit_contador.rs`.

## O que tem

- **Como usar:** os passos, o tempo estimado, o progresso por tema (fórmulas `COUNTIFS`) e a legenda da
  conferência no texto oficial.
- **Comece por aqui:** as perguntas que mais mudam o R$, cada uma com as duas leituras, o valor de cada
  uma e a diferença (fórmula).
- **Regras:** uma linha por regra, por tema (Simples, Presumido, MEI, reforma 2027, prazos e guias,
  contábil, extrato), com as de ponto em aberto primeiro: o que a Ledvia faz hoje, exemplo, base legal
  com link oficial, veredito (igual, diferente e corrigido, interpretação, não aberto, sem texto
  oficial) e a regra completa.
- Só as colunas **Confere?** (OK, Diferente, Não sei) e **Como o escritório faz** aceitam digitação; o
  resto fica protegido, sem senha.

Tempo estimado: 2 min por pergunta de topo, 45 s por regra com ponto em aberto e 20 s pelas outras.

## Ler de volta

```sh
cargo run -p dados --bin kit_contador -- ler planilha-devolvida.xlsx
```

Lista o que o contador marcou como Diferente ou Não sei (e qualquer OK com texto), com o texto dele.
Cada item vira uma linha na tabela de divergências do [acompanhamento](acompanhamento.md) e um teste
automático antes de mudar o código. O teste `kit_contador::testes::gera_preenche_le_de_volta` gera o
kit com respostas, lê de volta e confere.
