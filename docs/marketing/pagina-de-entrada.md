# Página de entrada: provas, o que falta e roteiro do vídeo

> Uso interno. Conferido em 27/12/2026 por leitura do código (os testes citados não foram rodados aqui).
> A página está em rascunho em `site/inicio/index.html`. Nada foi publicado nem enviado.

**Para quem:** dono de escritório contábil de 3 a 15 pessoas, com clientes do Simples, que nunca ouviu falar da Ledvia.
**O que a pessoa faz:** pede uma conversa de 20 minutos ou abre a calculadora de março.

## 1. A prova de cada frase

| Frase da página | Prova | Limite |
|---|---|---|
| Escritórios de 3 a 15 pessoas, com clientes do Simples | Perfil do piloto: `docs/PLANO-LANCAMENTO.md`, `docs/piloto/vinte-escritorios.md` | É para quem oferecemos, não quem já usa |
| O código faz as contas; com os mesmos dados, o mesmo número | Resultado e caixa: `dados/src/metricas.rs`, `motor/src/metricas.rs`. DAS: `motor/src/simples.rs`. Instrução à IA: `backend/src/ia/fechamento.rs` (`INSTRUCAO`) | Valor de lançamento vem do arquivo enviado; dado errado na entrada dá conta errada |
| A IA só explica | Texto do mês: `backend/src/ia/fechamento.rs`. Perguntas: `backend/src/ia/agente.rs` | Ela também **sugere**: grupo de conta, leitura de planilha nova, propostas. Só entra com aprovação (ver `o-que-a-ia-nao-faz.md`, parte 1). Se perguntarem, dizer |
| Cada valor em R$ do texto é comparado; sem bater na segunda tentativa, aquele texto não aparece | `motor/src/verificador.rs`, `fechamento.rs` (`explicar_conferido`), `agente.rs` | No fechamento, entra no lugar o texto montado por regras. A conferência não pega tudo: a página diz isso |
| Uma pessoa do escritório aprova e antes vê o que falta | Único lugar que aprova: `fechamento.rs` (`definir_revisao`). Lista do que falta: `dados/src/aprovacao.rs` (`pendencias`) | O analista também aprova. Dá para aprovar com pendência, confirmando; fica registrado |
| Até lá, Excel e PDF saem com "prévia" | Excel: `dados/src/relatorio.rs` (`PREVIA`). PDF: `frontend/src/components/FolhaFechamento.tsx` | |
| Clique no valor e veja cada lançamento, com data, descrição e fonte; a soma é conferida | `dados/src/recibo.rs` (`recibo`, teste `recibo_bate_com_a_dre_e_a_ponte_fecha`), `frontend/src/components/Recibo.tsx` | Vale para cada grupo do fechamento. A linha "Resultado" não abre lista. No celular, a fonte aparece ao abrir o lançamento |
| A Ledvia faz a conta dos dois caminhos; sem saber quem compra, mostra mínimo e máximo | `motor/src/reforma.rs` (`simular_faixa`, `decidir`), `dados/src/reforma.rs` | Regras 22 e 23 ainda por validar |
| Escolha de 1º a 31/03/2027, valendo de julho a dezembro | `motor/src/reforma.rs` (`proxima_janela`), fontes em `decisao-de-marco.md` | Lido em resumos de busca, não no texto oficial. A página avisa |
| Calculadora sem cadastro; conta no navegador; arquivos não são enviados | `site/decisao-de-marco/app.js`: o único pedido que faz é o do próprio `decisao.wasm` | A página dela ainda busca a fonte no Google Fonts: não leva arquivo, mas é um pedido externo |
| Entra planilha, OFX e XML | `dados/src/fontes/mod.rs` | |
| Omie, Conta Azul e Bling construídos, não testados com conta real | `dados/src/fontes/omie.rs`, `conta_azul.rs`, `bling.rs`; pendência em `docs/PLANO-LANCAMENTO.md` | |
| Arquivo para importar no Domínio, não testado em importação real | `motor/src/dominio.rs`, `dados/src/dominio.rs` | Só sai de mês aprovado, com CNPJ e contas ligadas. Regra 28 |
| Não transmite PGDAS-D, SPED nem eSocial; DAS é estimativa | `docs/piloto/proposta.md`; aviso em `motor/src/simples.rs` | |
| Regras em validação; nenhum escritório no dia a dia | `docs/piloto/regras-para-validar.md`; nenhum registro de uso no repositório | **O fundador confirma as duas** |
| Não serve para só MEI ou só Lucro Real; estimamos o imposto só do Simples e do Lucro Presumido | `frontend/src/pages/Cenarios.tsx` (aviso para outros regimes) | O Lucro Presumido entrou em 27/12/2026, com regras por validar |

## 2. As imagens

São recortes da demo, sem mudar número nem texto: `scripts/site/capturar-inicio.cjs` tira e
`scripts/site/comprimir-inicio.py` comprime. A mesma empresa fictícia (Padaria Pão Dourado) aparece nas três.
Os valores da decisão batem com `docs/piloto/proposta.md`.

- Há versão de computador e de celular, clara e escura; o navegador baixa só a que usa.
- A barra "Demonstração com dados fictícios" foi escondida porque cobre a tela. A legenda de cada imagem diz que os dados são fictícios.
- Nenhuma imagem mostra texto escrito pela IA: na demo ela fica desligada e o texto do mês sai de regras. Não dizer o contrário.
- Se a tela do produto mudar, tirar de novo.

**Peso total, sem compactação no servidor** (página, fonte e as três imagens): 182 a 186 KB no computador, 158 a 161 KB no celular.
São 4 pedidos, nenhum para fora. Sem JavaScript.

## 3. O que falta para ir ao ar

- [ ] **Fundador:** aprovar o texto e dar o contato. Em `site/inicio/index.html`, preencher o `href` de `#contato` e tirar o
      `hidden` (é o mesmo marcador das outras páginas). Os outros botões de conversa descem até ele. **Sem isso, quem chega
      por conta própria não tem como pedir a conversa.** Com o contato no ar, rever a frase "Recebeu esta página de alguém da Ledvia?".
- [ ] **Contador ou tributarista:** confirmar datas e alíquotas de março no texto oficial.
- [ ] Montar a calculadora (`scripts/site/montar-decisao.sh`) e publicar as três pastas de `site/` juntas: os links entre elas são relativos.
- [ ] Revisão do advogado na página "O que a nossa IA não faz", que esta liga.
- [ ] Domínio e hospedagem. Depois, tirar o `noindex` e criar a imagem que aparece ao compartilhar o link.
- [ ] **Preço:** fora da página de propósito, ainda em teste. Depois de 31/03/2027, trocar a parte de março.

## 4. Roteiro do vídeo da demo (85 segundos)

Gravação da tela com voz. Cerca de 170 palavras. Legenda fixa o tempo todo: **"Empresas e números fictícios"**.

**Antes de gravar:** abrir a demo do escritório, em tela larga e tema claro. **Não clicar nem passar o mouse em
"Conversar 20 minutos"**: o endereço traz o contato do fundador e aparece no canto do navegador. Cortar a barra na edição.

| Tempo | Mostrar | Fala |
|---|---|---|
| 0 a 10 s | Fechamentos, com a lista de clientes; abrir a Padaria Pão Dourado | "Esta é a Ledvia, um sistema para escritórios contábeis com clientes do Simples. Aqui estão os clientes do mês. Vou abrir um deles, uma padaria fictícia." |
| 10 a 25 s | O quadro "Decidi, Supus, Olhe aqui" | "O fechamento já vem com um resumo: o que o sistema decidiu, o que supôs e o que você precisa olhar. Neste mês, há três mil reais de receita de uma nota que foi cancelada." |
| 25 a 42 s | Clicar em "Ver a conta" da Receita bruta; descer a lista | "De onde vieram os noventa e um mil de receita? Eu clico e vejo os vinte e dois lançamentos, um por um. A soma confere com o resultado." |
| 42 a 57 s | Fechar; clicar em "Aprovar o mês" e parar na lista do que falta | "Quem aprova é uma pessoa do escritório. Antes, ela vê o que falta resolver. Até aprovar, tudo sai marcado como prévia." |
| 57 a 75 s | Oportunidades, decisão de março, Padaria, "Ver a conta" | "Em março, cada cliente do Simples poderá escolher: IBS e CBS no DAS ou por fora. Para a padaria, por fora custaria vinte e dois mil a mais no semestre. A conta está aqui. Confirme a regra antes de recomendar." |
| 75 a 85 s | Tela final: "O código calcula. A IA explica. O escritório aprova." | "O código calcula, a IA explica e o seu escritório aprova. Quer ver com calma? Peça uma conversa de vinte minutos." |

**Não dizer no vídeo:** horas economizadas, número de clientes, que o texto da tela foi escrito pela IA (na demo não foi),
nem que transmite obrigações.
