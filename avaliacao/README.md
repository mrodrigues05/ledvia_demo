# Avaliação da leitura de planilhas

`planilhas/` tem 12 planilhas **sintéticas** (empresas e valores inventados) escritas para
imitar o que chega aos escritórios, cada uma com o seu gabarito (`<arquivo>.gabarito.json`):

| Arquivo | O que testa | Dificuldade |
|---|---|---|
| e01 | extrato com título, valor com sinal, saldo e linha de saldo final | fácil |
| e02 | débito e crédito em duas colunas, separador vírgula | fácil |
| e03 | livro caixa com entrada/saída, datas do Excel, subtotal por mês | média |
| e04 | contas a receber e a pagar em abas separadas (o tipo vem da aba) | média |
| e05 | DRE mês a mês (matriz), linhas de grupo e de total | média |
| e06 | três empresas no mesmo arquivo, uma aba para cada | média |
| e07 | colunas fora de ordem, valor como texto "R$ 1.234,56" | média |
| e08 | despesa entre parênteses, ano com dois dígitos | difícil |
| e09 | mês numa linha separadora e só o dia na coluna de data | difícil |
| e10 | cabeçalho em duas linhas com célula mesclada | média |
| e11 | texto separado por tabulação, tipo C/D, rodapé com observações | média |
| e12 | aba de resumo que repete os totais (não pode contar duas vezes) | difícil |

O gabarito sai do **gerador** (`scripts/avaliacao/gerar_planilhas.py`, semente fixa), nunca
do leitor avaliado. O placar compara, por arquivo: empresas encontradas (e nenhuma a mais),
número de lançamentos, receita e despesa **ao centavo** no total e mês a mês, e o grupo da
DRE das contas sem ambiguidade (aluguel, vendas, tarifa, juros, DAS...).

```bash
cargo test -p backend --test avaliacao_leitura -- --nocapture   # regras, contra a linha de base
cargo run -p backend --bin avaliar_leitura                     # regras, relatório JSON
cargo run -p backend --bin avaliar_leitura -- --ia             # IA de verdade (custa tokens)
```

`linha_de_base_regras.json` guarda o que a leitura por regras acerta hoje; o `cargo test`
falha se algum arquivo que era lido certo deixar de ser, ou se meses e grupos certos caírem.

## Resultado atual

| Leitura | Arquivos certos | Meses certos | Grupos certos |
|---|---|---|---|
| Regras, antes das correções desta rodada | 10/12 | 36/42 | 54/69 |
| Regras, agora | 12/12 | 42/42 | 69/69 |
| IA | ainda não medido (precisa de credencial) | | |

O que a primeira medição mostrou e foi corrigido no motor: contas a pagar/receber só com
vencimento (sem coluna "Data"), o tipo vindo do nome da aba ("A receber"/"A pagar"), coluna
"Lançamento" como descrição, mês em linha separadora com só o dia na data, nome da empresa
ao lado do assunto no título ("Studio X — contas a receber") e rendimento de aplicação como
receita financeira.

**Cuidado ao ler o 100%:** o conjunto e as correções foram escritos pela mesma pessoa, então
o número mede regressão, não acerto no mundo real. O próximo passo é juntar planilhas reais
(anonimizadas) dos primeiros escritórios, com o gabarito conferido pelo contador, e medir
regras e IA nelas. Basta colocar o arquivo e o `.gabarito.json` nesta pasta.

# Avaliação das regras da IA

`respostas_ia.json` tem 124 respostas **fictícias** (65 boas e 59 ruins) para medir as regras de
`motor/src/regras_ia.rs` sem chamar a IA. `quebra` diz qual regra a resposta deveria disparar;
`escapa` marca a ruim que a conferência sabidamente não pega.

```bash
cargo test -p motor --lib regras_ia -- --nocapture   # imprime o placar; falha se piorar
```

Resultado de cada lote na **primeira** vez que rodou, antes de ajustar as regras com ele:

| Lote | Boas com alarme falso | Ruins não pegas |
|---|---|---|
| 1 | 1 de 39 | 9 de 35 (8 já esperadas) |
| 2 | 0 de 14 | 6 de 12 |
| 3 | 0 de 12 | 3 de 12 |
| Hoje, com os três | 0 de 65 | 10 de 59 |

O placar de hoje é melhor porque as regras foram ajustadas com esses casos: ele serve para
notar piora, não para prever o acerto com a IA de verdade. Quem escreveu os casos escreveu as regras.
