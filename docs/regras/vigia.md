# Vigia semanal da lei

Toda segunda-feira, às 06:17 UTC, o workflow `Vigia semanal da lei` (`.github/workflows/vigia-semanal.yml`)
roda `scripts/vigia/vigia.py`. Também dá para rodar à mão: na aba Actions, "Run workflow", ou no terminal:

    python3 -I scripts/vigia/vigia.py                 # compara e grava docs/regras/vigia.json
    python3 -I scripts/vigia/vigia.py --nao-gravar    # só compara

Não custa nada: só a biblioteca padrão do Python e o GitHub Actions. Não abre issue, não faz commit, não manda
e-mail nem mensagem.

## O que ele olha

- Cada link de [regras.json](regras.json) em site do governo (gov.br, leg.br, jus.br).
- As normas-chave de [scripts/vigia/fontes.json](../../scripts/vigia/fontes.json): LC 123/2006 compilada, LC
  214/2025 e os Anexos XVIII a XXII (tabelas do Simples de 2027), LC 227/2026, Res. CGSN 140/2018 (texto original
  no DOU), 190, 196, 199 e 200/2026.
- A busca do Diário Oficial por "Resolução CGSN": aponta resolução nova do Comitê Gestor do Simples.

De cada página sai só o texto normativo (no DOU, do "Órgão:" até "Este conteúdo não substitui"; no Senado, o
corpo da norma; no gov.br, o corpo da notícia). Menu, cabeçalho e rodapé ficam fora, porque mudam à toa. PDF é
comparado pelos bytes.

## O que fica guardado (`docs/regras/vigia.json`)

Por fonte: `sha256` e `tamanho` do texto, `conferido_em` (última leitura), `lido_desde`, `mudou_em`, as regras
que dependem dela e `linhas` (6 letras de hash por linha, para achar as linhas novas). O texto não é guardado.
`estado` é `ok`, `nao_abriu` (erro de rede ou HTTP), `sem_texto` (abriu sem o texto esperado) ou `verificacao`
(página de verificação de robô, que nunca é contornada). Fonte que não abriu guarda a última leitura boa.

O `vigia.json` só muda no repositório quando alguém comita: o workflow envia o novo como artefato.

## Como ler o relatório

O relatório sai no resumo da execução (aba Actions, a execução, "Summary") e no artefato `vigia-<número>`.

- **Nada mudou** (job verde): nenhuma fonte que abriu mudou. Confira só a lista "Não abriram".
- **Mudou** (job vermelho): para cada fonte, o link, as regras que dependem dela (números de
  [regras-para-validar.md](../piloto/regras-para-validar.md)), as datas, e as linhas novas ou alteradas, cada uma
  com o artigo ou anexo em que está. Na busca do DOU, os atos novos.
- **Não abriram**: não falha o job. Planalto e alguns sites estaduais costumam recusar robô; a página de
  verificação aparece marcada. Abra à mão quando a regra for importante.
- **Lidas pela primeira vez**: fonte nova (link novo em `regras.json` ou `fontes.json`), sem comparação.

## O que fazer quando mudou

1. Abra o link e leia o trecho novo. Mudança de texto sem efeito (correção de digitação, nova compilação com as
   mesmas palavras) também aparece: só olhar.
2. Se muda a regra: siga "Como atualizar" do [README](README.md) (a fonte contraria a regra: não mude o cálculo
   sem texto claro, anote em `observacao` e abra uma demanda).
3. Ato novo do CGSN na busca do DOU: abra, veja se mexe em alguma regra e, se for norma-chave, acrescente em
   `scripts/vigia/fontes.json`.
4. Baixe o `vigia.json` do artefato (ou rode o script no terminal) e comite junto com a revisão, para a próxima
   semana comparar com a leitura nova.
