# Jornada do mês

Usa o sistema como um contador, só pela tela: cria um cliente, envia uma planilha bagunçada, trata as pendências,
pede uma informação ao cliente, aprova o mês, baixa Excel e PDF e entra como o cliente, no celular.

    cargo build -p backend && (cd frontend && npm run build)
    node scripts/jornada/mes.cjs

- `BACKEND` e `FRONTEND_DIST` apontam outro binário e outra pasta de telas. `FOTOS` escolhe onde ficam as imagens.
- Sobe um servidor próprio, com banco novo, sem chave de IA, sem agendador e sem acesso à internet; apaga tudo no fim.
- A API só é usada para criar o escritório. Leva cerca de meio minuto.
- O texto do PDF só é conferido se o `pdftotext` estiver instalado.

**Falha** quando um passo trava (diz o passo e guarda `travou.png`) ou quando um número da tela, do Excel ou do PDF
é diferente da soma da planilha, feita à parte em `planilha.cjs`.

**Defeitos já relatados** aparecem no fim como "ainda" ou "SUMIU" e não derrubam a jornada. Com `ESTRITO=1`, derrubam.
Quando um sumir, troque o `defeito(...)` por uma conferência que falha.

A planilha (`planilha.cjs`) é fictícia e sempre dos três últimos meses: nomes informais, valores em texto, uma conta sem
grupo, um lançamento sem conta, um repetido, uma data que não existe e uma conta de luz quatro vezes maior.
