# Como contribuir

Obrigado por querer ajudar. Relatos de erro, ideias e pull requests são bem-vindos, em
português ou em inglês.

## Relatar um erro ou sugerir algo

- **Erro**: abra uma [issue](https://github.com/lgili/jabuti/issues/new/choose) dizendo o
  que você fez, o que esperava e o que aconteceu, com a versão do Jabuti e o sistema.
- **Ideia ou dúvida**: use as [Discussions](https://github.com/lgili/jabuti/discussions).
- **Nunca anexe dados financeiros reais** (extratos, notas de corretagem, prints com
  valores, CPF): o repositório é público. Para mostrar um problema, use os dados de
  demonstração do app ou apague os valores do arquivo antes.

## Onde é mais fácil ajudar

- **Nota de corretagem de outra corretora.** O leitor confere que os números fecham com o
  líquido e recusa o que não fecha. Um modelo novo precisa de um teste com o texto da
  nota e valores trocados por inventados (`crates/import/src/note.rs`).
- **Extrato CSV de um banco que não é lido** (`crates/import`).
- **Logotipo de banco que falta** (`apps/desktop/src/assets/banks`, com a origem anotada
  no README da pasta).
- **Tradução e textos** (`apps/desktop/src/lib/pt.ts`).

Para algo maior (uma tela nova, uma mudança no banco de dados ou na sincronização),
abra uma discussão antes de escrever o código: evita trabalho perdido.

## Rodar o projeto

Precisa de Rust (stable), Node 24 e pnpm 10; os detalhes por sistema estão em
[Desenvolvimento](README.md#desenvolvimento).

```sh
pnpm install
pnpm dev      # abre o app com recarga automática
pnpm check    # tipos, traduções, fmt, clippy e testes (o mesmo do CI)
```

Na primeira vez, escolha **Carregar dados de demonstração**: dá para testar quase tudo
sem conectar um banco.

## Regras do código

- **Dinheiro nunca é float.** Os valores são `rust_decimal` no Rust e strings na
  interface; as somas são feitas no Rust.
- **Regra de negócio fica em `crates/core`**, sem I/O, com teste.
- **Textos da interface em inglês** dentro de `t("...")`, com a tradução em
  `apps/desktop/src/lib/pt.ts`. O `pnpm check` falha se faltar uma.
- **Segredos no chaveiro do sistema**, nunca no banco de dados nem em log.
- **Nada de dados pessoais** em testes, fixtures ou imagens: só dados inventados.
- **Mudança no banco de dados** é uma migração nova no fim da lista (nunca editar uma
  antiga): aparelhos só sincronizam na mesma versão do esquema.
- Um limite conhecido deixado de propósito leva um comentário
  `shortcut: <o limite>, <quando vale resolver>`.

## Pull requests

- Uma mudança por commit, no formato [Conventional Commits](https://www.conventionalcommits.org/pt-br/)
  (`feat(import): ...`, `fix(cards): ...`), com a mensagem em inglês.
- `pnpm check` passando.
- Uma linha no `CHANGELOG.md`, em `## [Unreleased]`, quando a mudança aparece para quem
  usa o app.
- Código novo é licenciado sob a [MIT](LICENSE), como o resto. Não copie código de
  projetos com licença incompatível (GPL, AGPL, sem licença).
