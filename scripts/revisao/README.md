# Revisão do DAS (demanda R1)

O DAS do Simples refeito só pelo texto da regra, sem ver o motor, e comparado com o que o sistema devolve.

```
python3 scripts/revisao/casos.py                                     # refaz casos.json
BACKEND=caminho/do/backend python3 scripts/revisao/comparar.py       # todos os casos, menos de 1 minuto
BACKEND=caminho/do/backend python3 scripts/revisao/comparar.py "fator R"   # um grupo, ou o id de um caso
```

`FRONTEND_DIST` aponta para um `frontend/dist` já montado e `PORT` troca a porta (4951). Só usa a
biblioteca padrão do Python. O servidor sobe em banco novo, sem IA, e é encerrado no fim. Sai com 1 se há diferença.

- `das.py`: a conta, em centavos inteiros e frações. O começo diz quais tabelas foram confirmadas.
- `casos.py` e `casos.json`: 350 casos fictícios. `esperado` segue os itens 19, 32 e 33 de
  `docs/piloto/regras-para-validar.md`; `esperado_lei` só aparece quando a lei, como a lemos, dá outro valor.
- `comparar.py`: lança os casos pela API (planilha e notas em XML) e compara ao centavo.

## Resultado em 28/12/2026, depois da correção do motor (M1)

371 casos, 371 iguais em tudo. Antes da correção eram 350 casos com 140 diferenças: alíquota efetiva arredondada em 6
casas (110), recusa acima de R$ 4,8 milhões (15), fator R arredondado em vez de cortado (9), primeiro mês do fator R (2),
"Venda cancelada" (3) e receita sem folha (1). Todas foram corrigidas no motor, menos a recusa, que virou regra.

O que mudou aqui, só porque a **regra** mudou ou ficou clara (item 19), nunca para copiar o motor:

- De 01/2027 em diante a janela termina um mês antes, e o 1º e o 2º mês de atividade ficam na 1ª faixa com fator R de 0,28.
  A leitura "lei" já tinha a janela.
- Empresa que já vendia no começo da janela usa a soma dos 12 meses, como a leitura "lei" já fazia.
- Acima de R$ 4,8 milhões o esperado é a recusa que diz o limite (`"recusado": true`).
- 21 casos novos (351 a 371): empresa nova em 2027, dezembro de 2026 alto e empresa antiga com meses vazios.

O corte do fator R, o 0,28, o 0,01, a "venda cancelada" e o arredondamento só no fim já estavam na conta antes da correção.

`esperado_lei` ainda difere em 4 casos (136, 150, 356 e 363): empresa nova com mês vazio depois da abertura. A lei divide
por todos os meses desde a abertura; o sistema não guarda essa data, usa só os meses com receita e avisa.

# Revisão do Lucro Presumido, do INSS e da comparação de regimes (demanda R2)

A mesma ideia para os itens 40 a 43 e 47 a 49. A conta e os casos foram gravados antes de abrir o motor.

```
BACKEND=caminho/do/backend python3 scripts/revisao/comparar_presumido.py                      # todos, cerca de 15 segundos
BACKEND=caminho/do/backend python3 scripts/revisao/comparar_presumido.py "acerto"             # um grupo, ou o id de um caso
HOJE=2028-01-15 BACKEND=caminho/do/backend python3 scripts/revisao/comparar_presumido.py      # com os meses de 2027 já fechados
```

- `presumido.py`: a conta. "Leitura" marca escolha nossa onde o texto não decide.
- `casos_presumido.py`: 442 casos fictícios, gerados na hora com semente fixa. Os 4 do grupo "depois do motor" vieram depois de ler o código.
- `comparar_presumido.py`: lança pela API e compara ao centavo (usa a porta 4981 e as chamadas de `comparar.py`).
- `relogio.c`: com `HOJE`, adianta o relógio só do servidor de teste. Sem isso, o acerto de dezembro e as janelas de 2027
  não aparecem, porque o mês ainda não terminou. Precisa do `cc`.

## Diferenças em 28/12/2026

Relógio de hoje: 359 iguais ao centavo, 75 só com arredondamento, 8 diferentes. Com `HOJE=2028-01-15`: 347, 78 e 17.
Antes da correção M1 eram 293, 138 e 11; e 281, 141 e 20. Corrigidos: alíquota do DAS com 6 casas, 184 ("Vendas
canceladas"), 439 (o informado agora troca só a própria conta da folha) e 332 (pró-labore que falta não é zero).

| Causa | Casos | Onde | Quem parece certo |
|---|---|---|---|
| Centavos: o sistema arredonda cada parte da base antes do imposto; a conta, só no fim (até 2 centavos no trimestre) | 75 e 78 | `motor/src/presumido.rs`, `vezes` e `repartir` | A regra não diz |
| Acerto do ano basta ter janeiro na base: um mês vazio no meio não impede | 442 | `motor/src/presumido.rs`, `tem_o_ano` | Duas leituras |
| Sem janeiro, a CSLL de 2026 acerta assim mesmo, porque só olha abril a dezembro | 154 | `motor/src/presumido.rs`, `tem_o_ano` | O sistema |
| Acerto maior que o imposto: `ajuste` mostra só o que coube; o total é igual (zero) | 124, 131 a 134, 158, 244 | `motor/src/presumido.rs` | Só forma de mostrar |
| Devolução maior que a venda: o mês (e o trimestre) aparece zerado, não negativo; o imposto é igual | 182, 183, 236 | `motor/src/presumido.rs`, `liquida` | Só forma de mostrar |
| Folha só informada: entra no fator R | 336 | `motor/src/comparar.rs`, `Contexto` | O sistema |
| Meses vazios no meio da janela contam e pagam INSS informado | 385 | `motor/src/comparar.rs`, `meses` | O sistema |
| Transporte de cargas no Anexo I aponta vencedor; passageiros no III fica a confirmar | 396, 397 | `motor/src/comparar.rs`, "não combinam" | Duas leituras |
| Salário zero informado dispensa RAT e terceiros | 441 | `motor/src/comparar.rs`, `precisa_encargos` | O sistema |
