# companion-module-kairo-presenter

Bitfocus Companion module for [Kairo](https://kairopresenter.com): step scripture, lyrics and slides, clear layers and control live video from a Stream Deck, with buttons that show what is on air.

See [companion/HELP.md](companion/HELP.md) for setup. The module speaks Kairo's Remote Control API over a pinned TLS connection.

## Development

```sh
corepack enable
yarn install
yarn test         # type-check and unit tests
yarn package      # builds kairo-presenter-1.0.0.tgz for Companion's module import
```

Needs Node 22 and Companion 4.3 or later.
