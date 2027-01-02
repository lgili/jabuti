# Jabuti Finanças 🐢

**App de finanças pessoais e investimentos, gratuito e de código aberto, com os dados no seu computador — Mac, Windows, Linux, Android e iPhone.**
Feito para o Brasil: bancos pelo Open Finance, investimentos da B3 e Imposto de Renda.

> Como o jabuti: devagar e sempre, leva a casa nas costas e o casco guarda o que está
> dentro. Seus dados ficam nos seus aparelhos.

🇺🇸 **[Read in English](README.en.md)** · [Site](https://lgili.github.io/jabuti/)

[![Última versão](https://img.shields.io/github/v/release/lgili/jabuti?label=vers%C3%A3o)](https://github.com/lgili/jabuti/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/lgili/jabuti/total?label=downloads)](https://github.com/lgili/jabuti/releases)
[![Licença MIT](https://img.shields.io/github/license/lgili/jabuti?label=licen%C3%A7a)](LICENSE)
[![Estrelas no GitHub](https://img.shields.io/github/stars/lgili/jabuti?style=social)](https://github.com/lgili/jabuti/stargazers)

▶️ **[Experimente no navegador](https://lgili.github.io/jabuti/demo/)**: o app de verdade com
dados inventados, sem instalar nada.

⭐ Se o Jabuti for útil para você, [deixe uma estrela](https://github.com/lgili/jabuti/stargazers): é assim que outras pessoas encontram o projeto.

[![Um passeio pelo app: início com as contas e a fatura aberta do cartão, o mês, o calendário com o saldo dia a dia, orçamento, transações, metas, investimentos, rentabilidade e o screener de ações](docs/screenshots/tour.gif)](https://lgili.github.io/jabuti/demo/)

<sub>Todas as telas usam os dados de demonstração do app: pessoas e saldos inventados.</sub>

## O que ele faz

- **Todas as contas num lugar só.** Contas e cartões pelo Open Finance
  ([Meu Pluggy](https://meu.pluggy.ai), gratuito) ou por extratos OFX/CSV. Saldos,
  patrimônio ao longo do tempo, várias moedas.
- **Para onde o dinheiro foi.** Categorias que aprendem com as suas correções, fila de
  revisão, orçamentos, diagrama do fluxo do dinheiro e as assinaturas achadas no seu
  histórico, com aviso quando uma fica mais cara.
- **Mês a mês.** O que entrou, o que saiu e o que sobrou em qualquer um dos últimos 12
  meses, cada categoria contra o seu normal, e um toque leva da categoria às transações.
- **Metas e o que vem pela frente.** Metas de poupança e reserva de emergência (N meses do
  seu próprio gasto), cada uma com o ritmo em que você está guardando e quando chega lá;
  um calendário dos próximos 30 dias com contas, cobranças que se repetem, parcelas de
  empréstimo, seu salário e dividendos previstos, com o saldo do banco dia a dia e um
  aviso quando ele não vai cobrir o que vence.
- **Empréstimos e projetos.** Financiamento de carro ou casa (Price ou SAC) com o saldo
  devedor descontado do patrimônio, amortizações extras que mostram os juros que poupam
  antes de você fazer, e `#tags` nas notas para ver quanto custou uma viagem ou uma
  reforma, com limite por tag, por mês ou no total, se quiser.
- **Investimentos, com rentabilidade que quer dizer alguma coisa.** Importe os extratos
  da B3: posições a preço médio, avaliadas pelo fechamento da bolsa, e rentabilidade
  ponderada pelo tempo ao lado do CDI e do Ibovespa, para aporte não contar como lucro.
  Tesouro Direto pelo preço diário do Tesouro; cripto digitada à mão.
- **O que comprar este mês.** Defina a carteira que você quer (ex.: BOVA11 50%, HGLG11
  30%) e digite quanto vai investir: o valor vai para o que está mais abaixo do alvo, em
  cotas inteiras, sem vender nada.
- **Screener de ações (computador).** Todas as ações brasileiras com liquidez, pontuadas
  em qualidade, valor, balanço, momento, crescimento e baixa volatilidade contra o próprio
  setor, a partir das demonstrações anuais da CVM e dos preços da B3. Cada nota abre nos
  números por trás dela, com alertas de dificuldade financeira, lucro inflado (Beneish) e
  dívida alta, um teste de convicção por reamostragem e a Fórmula Mágica de Greenblatt
  lado a lado. Os fundos imobiliários (FIIs) têm aba própria, comparados com fundos do
  mesmo tipo. Só dados públicos; números para estudar, não recomendação.
- **Imposto de Renda.** Bens em 31 de dezembro pelo custo, rendimentos isentos e
  tributáveis, e o imposto mensal sobre vendas: day trade, a isenção de R$ 20 mil em
  ações, prejuízos a compensar e o DARF a pagar, com o vencimento no calendário e um
  lembrete cinco dias antes. Os campos da declaração de cada ativo (grupo, código, CNPJ,
  discriminação para colar) com botões de copiar e exportação em CSV.
- **Avisos.** Notificações opcionais de fatura do cartão vencendo em 3 dias, orçamento em
  80% ou estourado, assinatura que ficou mais cara ou cobrança muito acima do normal da
  categoria. Calculados no seu aparelho.
- **Casais.** Cada pessoa tem as suas conexões; veja tudo junto ou uma pessoa por vez.
- **Sua própria IA, só para leitura.** Um servidor [MCP](https://modelcontextprotocol.io)
  embutido deixa o Claude ou outro assistente responder perguntas sobre o seu dinheiro,
  no nível de detalhe que você escolher. Ou pergunte dentro do app, com a sua chave da
  API do Claude ou um Ollama local.
- **Modo privacidade** esconde todos os valores com um clique, para compartilhar a tela.

![Para onde o dinheiro foi: receitas à esquerda, categorias à direita](docs/screenshots/money-flow.png)

## Instalar

Baixe a última versão em [Releases](https://github.com/lgili/jabuti/releases):

| Sistema | Arquivo | Na primeira vez |
|---|---|---|
| macOS (Apple Silicon e Intel) | `.dmg` | Enquanto não é assinado: clique com o botão direito no Jabuti em Aplicativos → **Abrir** |
| Windows 10/11 | `-setup.exe` (ou `.msi`) | Enquanto não é assinado: SmartScreen → **Mais informações** → **Executar assim mesmo** |
| Linux | `.AppImage`, `.deb` ou `.rpm` | Guarda os segredos pelo Secret Service (GNOME Keyring, KWallet) |
| Android 7+ | `_android.apk` | Abra o arquivo no telefone e permita a instalação quando o Android pedir |
| iPhone (iOS 15+) | compilado no seu Mac | Ainda não está na App Store: [instale você mesmo](#instalar-no-iphone) com um Apple ID gratuito |

Na primeira vez, escolha **Carregar dados de demonstração** para conhecer o app; depois
conecte um banco ou importe um extrato. Os dados reais substituem os de demonstração.

### No seu próprio servidor (Docker)

Prefere abrir o Jabuti no navegador, de qualquer aparelho da casa? Ele também roda como
um contêiner, com os dados num volume seu e uma senha para a casa:

```bash
docker run -d -p 127.0.0.1:8080:8080 -v jabuti-data:/data -e JABUTI_PASSWORD='uma senha longa' ghcr.io/lgili/jabuti:latest
```

Abra <http://localhost:8080>. É o mesmo app, só mais uma opção ao lado dos instaladores,
e os apps de celular e de computador sincronizam com o servidor.
Para acessar de fora de casa, coloque HTTPS na frente: o passo a passo, o que fica no
volume e o que esta versão ainda não faz estão em [docs/self-hosted.md](docs/self-hosted.md)
(em inglês).

## Seus dados continuam seus

- Tudo fica num único arquivo SQLite no seu computador
  (`~/Library/Application Support/com.lgili.jabuti/jabuti.db` no macOS,
  `%APPDATA%\com.lgili.jabuti` no Windows, `~/.local/share/com.lgili.jabuti` no Linux). Sem
  conta do Jabuti, sem servidor do Jabuti, sem coleta de uso.
- As credenciais dos bancos ficam no chaveiro do sistema (Keychain no macOS, Gerenciador
  de Credenciais no Windows, Secret Service no Linux), nunca no banco de dados.
- O app só acessa a internet para:

| O quê | Onde | Quando |
|---|---|---|
| Sincronizar bancos | Pluggy, com as suas credenciais do Meu Pluggy | só se você conectar um banco |
| Preços de ações | arquivo público diário da B3 (COTAHIST) | quando você tem investimentos na B3 |
| CDI | API pública do Banco Central | quando você tem investimentos na B3 |
| Assistente | Anthropic, com a sua chave de API (o Ollama fica no seu computador) | só quando você pergunta algo |
| Atualizações | GitHub Releases | ao abrir, para ver se há versão nova |

O arquivo de preços traz todos os papéis negociados no dia, então baixá-lo não conta a
ninguém o que você tem.

## Celular (iPhone e Android)

<img src="docs/screenshots/phone.gif" width="260" align="right" alt="O app no celular: início, a fatura aberta do cartão, o mês, transações, investimentos e contas">

O app do celular sincroniza direto com o seu computador pelo Wi-Fi: sem conta e sem
servidor no meio. No computador, Configurações → Parear telefone mostra um QR code; leia
uma vez no app do celular (Configurações → Seu Mac). A partir daí o telefone sincroniza
sempre que abrir em casa. Fora de casa também, se você rodar um pequeno relay num servidor
seu: ele repassa a sincronização cifrada sem conseguir ler nada
([docs/relay.md](docs/relay.md)).

- O código traz uma chave nova de 32 bytes, guardada no chaveiro do sistema nos dois
  aparelhos (no Android, no armazenamento privado do app). As conexões usam o protocolo
  Noise (`NNpsk0`, ChaCha20-Poly1305): sem a chave nada passa, e cada sessão tem as suas
  próprias chaves.
- Cada mudança é registrada por linha; cada lado manda o que o outro ainda não viu. Quando
  a mesma linha mudou nos dois, vale a edição mais recente. Exclusões também sincronizam.
- Os bancos podem ser conectados em qualquer aparelho, e o telefone sincroniza sozinho ao
  abrir (no máximo a cada 6 horas), então só o telefone já basta. As chaves da Pluggy
  viajam dentro da sincronização cifrada para um aparelho pareado que não as tem (nunca
  por cima das que ele tem), então não importa qual você configurou primeiro: o outro não
  precisa digitá-las. Um banco é sincronizado pelos aparelhos que têm as chaves, e o
  resultado chega ao outro por esta sincronização. Extratos e importações da B3 são
  feitos no computador.
- Os dois aparelhos precisam da mesma versão do Jabuti; o mais antigo é avisado para
  atualizar.

### Instalar no iPhone

O app de iPhone ainda não está na App Store, então ele é compilado no seu Mac e assinado
com o seu próprio Apple ID. Uma conta gratuita funciona.

Você precisa, uma vez só:

1. Um Mac com [Xcode](https://apps.apple.com/app/xcode/id497799835) (abra uma vez para
   terminar a instalação), [Rust](https://rustup.rs), [Node.js](https://nodejs.org) e
   [pnpm](https://pnpm.io/installation).
2. Xcode → Settings → Accounts → **+** → seu Apple ID. Selecione-o → **Manage
   Certificates** → **+** → **Apple Development**.
3. O iPhone ligado por cabo, desbloqueado, com **Confiar** tocado. No iOS 16 ou mais novo,
   ligue Ajustes → Privacidade e Segurança → **Modo de Desenvolvedor** (o iPhone reinicia).

Depois, num clone deste repositório:

```bash
scripts/install-iphone.sh
```

Ele compila o Jabuti, instala no iPhone e abre. Se o iOS disser "Desenvolvedor Não
Confiável", vá em Ajustes → Geral → VPN e Gerenciamento de Dispositivo e confie no seu
Apple ID.

Com um Apple ID gratuito o app para de abrir depois de 7 dias: ligue o iPhone e rode o
script de novo. Seus dados ficam. Uma conta paga de desenvolvedor dura um ano. O app é
instalado com um identificador próprio, `jabuti.<seu time>`, porque um Apple ID não
assina o de outro time; use `JABUTI_BUNDLE_ID` para escolher um, e `JABUTI_DEVICE` quando
houver mais de um iPhone pareado.

## Investimentos da B3 e Imposto de Renda

![Investimentos: alocação por classe e posições](docs/screenshots/investments.png)

Importe as planilhas da área do investidor da B3 (*Extratos → Movimentação* ou
*Negociação*, baixadas em Excel). O Jabuti reconstrói cada posição a preço médio (a regra
brasileira), avalia pelo último fechamento da bolsa e mostra o que vem abaixo.

Tem as negociações numa planilha sua? O mesmo botão lê um CSV (ou Excel) com as colunas
`data, tipo, ativo, quantidade, preço` (`total` e `corretora` são opcionais):

```csv
data;tipo;ativo;quantidade;preço
10/03/2024;compra;PETR4;100;35,50
02/04/2024;venda;PETR4;40;38,00
01/06/2024;dividendo;PETR4;;90,00
```

Os nomes das colunas também valem em inglês, as datas também como `2024-03-10` e os números
com vírgula ou ponto. Um ativo que a B3 não negocia fica pelo custo.

**Ações dos EUA e outras moedas.** Acrescente a coluna `moeda` e as linhas em `USD` (ou
`EUR`, …) vão para uma carteira à parte, naquela moeda:

```csv
data;tipo;ativo;quantidade;preço;moeda
20/05/2024;compra;AAPL;3;190,00;USD
10/06/2024;desdobramento;NVDA;9;;USD
```

O patrimônio e os investimentos ganham o total em reais, pelo dólar (ou euro) de venda do
Banco Central. Para o fechamento das ações e ETFs dos EUA, cole em *Investimentos* a sua
chave gratuita da [Tiingo](https://www.tiingo.com): sem ela, a posição fica pelo custo. O
que está no exterior fica fora da rentabilidade contra o CDI, do aporte e do imposto de
renda, que seguem as regras da bolsa brasileira; um desdobramento entra como uma linha com
as ações recebidas.

O que o app mostra:

- **Rentabilidade**: o que a carteira rendeu por conta própria, mês a mês (Dietz
  modificado, encadeado), ao lado do CDI e do Ibovespa (pelo BOVA11, cuja taxa o deixa um
  pouco abaixo do índice).
- **Proventos**: dividendos, JCP e rendimentos de fundos por mês.
- **O que a declaração pede**: bens em 31 de dezembro pelo custo, rendimentos isentos e
  com imposto retido.
- **Imposto mensal sobre vendas**: ações 15% (isentas quando as vendas comuns de ações no
  mês ficam abaixo de R$ 20 mil), ETFs, BDRs e opções 15%, day trade e fundos
  imobiliários 20%. Cada tipo de prejuízo é levado adiante contra os ganhos do mesmo
  tipo; um DARF abaixo de R$ 10 espera o próximo; o vencimento é o último dia útil do mês
  seguinte.
- **Opções**: compradas ou lançadas, encerradas, em day trade ou que viraram pó (o
  lançador fica com o prêmio, o titular perde).
- **Imposto retido pela corretora** (0,005% das vendas do dia, 1% do ganho em day trade):
  estimado a partir das vendas e descontado do DARF.
- **Notas de corretagem** (PDF, no modelo SINACOR que a maioria das corretoras usa;
  conferido com notas reais no modelo usual, da Clear e do Inter), importadas com o mesmo
  botão dos extratos: as taxas do dia entram no custo do que foi comprado e saem do que a
  venda rendeu, e o imposto que a nota diz ter sido retido substitui a estimativa. Uma
  nota cujos números não fecham com o líquido é recusada, não adivinhada. As notas do ano
  ficam listadas ali, e cada uma pode ser removida.

É uma base para conferir: sem as notas o imposto retido é estimativa e as taxas ficam de
fora, uma opção exercida é sinalizada para você ajustar, e futuros, termo e ouro não
entram. As notas são novidade: compare as primeiras que importar com o PDF.

![Rentabilidade ao lado do CDI e do Ibovespa](docs/screenshots/returns.png)

![Imposto de Renda: bens em 31 de dezembro pelo custo](docs/screenshots/tax.png)

## Pergunte à sua IA sobre o seu dinheiro (MCP)

O Jabuti traz um servidor [MCP](https://modelcontextprotocol.io) só de leitura dentro do
próprio app. Ligue em **Seus dados → Assistentes de IA**, escolhendo o que os assistentes
podem ler:

| Nível | O que o assistente vê |
|---|---|
| Desligado (padrão) | nada |
| Resumos | saldos, gasto por categoria, fluxo do dinheiro, investimentos com rentabilidade contra CDI e Ibovespa, imposto sobre vendas; nenhum texto de transação |
| Tudo | também transações e assinaturas; CPF e CNPJ aparecem sempre mascarados |

Depois clique em **Adicionar ao Claude Desktop**: o Jabuti se adiciona aos servidores MCP
do Claude, mantendo o resto das configurações dele (o arquivo antigo fica ao lado como
cópia de segurança), e você reinicia o Claude. Para Claude Code, Cursor ou outros, o app
mostra o comando e este trecho com o caminho certo e um botão de copiar:

```json
{ "mcpServers": { "jabuti": { "command": "/Applications/Jabuti.app/Contents/MacOS/jabuti-desktop", "args": ["--mcp"] } } }
```

Ele abre o banco de dados só para leitura e confere o nível a cada chamada, então desligar
vale na hora.

### Ou pergunte dentro do app

A página **Assistente** conversa com as mesmas ferramentas de leitura e o mesmo nível.
Escolha onde ele roda: **Claude**, com a sua chave de API (guardada no chaveiro do
sistema; a pergunta e o que ele lê vão para a Anthropic), ou **Ollama** no seu computador,
de onde nada sai (`ollama pull qwen3`, ou qualquer modelo com chamada de ferramentas).

## O que vem pela frente

- App de iPhone na App Store e no TestFlight

## Desenvolvimento

Precisa de Rust (stable), Node 24 e pnpm 10. No macOS, as ferramentas de linha de comando
do Xcode; no Linux, os
[pacotes de sistema do Tauri](https://v2.tauri.app/start/prerequisites/#linux) mais
`libdbus-1-dev`.

```sh
pnpm install
pnpm dev      # abre o app de computador com recarga automática
pnpm check    # tipos, traduções, fmt, clippy, testes (o mesmo do CI)
```

```text
crates/core      tipos e regras do domínio (puro, sem I/O)
crates/storage   armazenamento SQLite e migrações
crates/import    extratos: OFX, CSV, planilhas da B3, preços diários da B3
crates/pluggy    cliente de Open Finance (Pluggy)
crates/mcp       servidor MCP só de leitura (stdio)
crates/sync      sincronização Mac ↔ iPhone pela rede local (Noise)
crates/relay     relay opcional para sincronizar fora de casa (só vê texto cifrado)
crates/server    servidor próprio: os mesmos comandos por HTTP, atrás de uma senha (Docker)
apps/desktop     casca Tauri (macOS, Windows, Linux, iOS) + interface em React
docs/adr         decisões de arquitetura
```

Dinheiro nunca é float: os valores são `rust_decimal` no Rust e strings na interface. A
interface é escrita em inglês e traduzida para o português
(`apps/desktop/src/lib/pt.ts`); o `pnpm check` falha se faltar uma tradução.

Versões: mude a versão em `apps/desktop/src-tauri/tauri.conf.json`, envie uma tag como
`v0.1.0`, e o workflow Release roda os testes em macOS, Windows e Linux, gera os
instaladores, instala e abre cada um, e os anexa a uma versão em rascunho. Rode-o à mão
pela aba Actions para ter os instaladores sem lançar uma versão.

O app se atualiza sozinho: ao abrir, lê o `latest.json` da última versão e oferece a
nova, que só instala se estiver assinada com a chave de atualização do projeto (metade
pública em `tauri.conf.json`; metade privada no segredo `TAURI_SIGNING_PRIVATE_KEY`).
Perdendo essa chave, os apps instalados não conseguem mais atualizar, então guarde uma
cópia.

## Contribuir

Relatos de erro, ideias e pull requests são bem-vindos: veja o
[CONTRIBUTING.md](CONTRIBUTING.md). Dúvidas e sugestões soltas cabem nas
[Discussions](https://github.com/lgili/jabuti/discussions).

## Licença

[MIT](LICENSE). Os logotipos dos bancos são marcas dos respectivos bancos, usados só para
identificar as contas: veja
[de onde vem cada um](apps/desktop/src/assets/banks/README.md).
