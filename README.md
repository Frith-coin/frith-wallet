# frith-wallet

The Frith wallet for Windows and Linux. Not independently audited.

## Run

Windows: open `frith-wallet.exe`. Linux: `./frith-wallet`.

Choose a password and write the 36 secret words on paper. Anyone with the words can take your
coins, and without them a lost computer means lost coins. Nobody from Frith will ask for them.

Payments can't be undone. Before sending, compare the first and last groups of the address
with the person you are paying.

To restore a wallet, choose "Restore from secret words". The first four letters of each word
are enough.

## Exchange wallet

Exchanges only accept deposits from an exchange wallet. Tick "Exchange wallet" when you make
one; it can't be changed later. Only the exchange you pay sees who sent the coins.

## Files

`%APPDATA%\Frith` or `~/.frith`; on the test network `Frith-test` or `.frith-test`. Your
wallet is `wallet.key`, encrypted with your password.

## Build

```sh
cargo build --release --locked
```

Windows needs GCC on `PATH`. Linux needs a C compiler, pkg-config and `libssl-dev`. Shared
code and documents are in [frith-node](https://github.com/Frith-coin/frith-node).

## License

MIT. [Credits](CREDITS.md), [third-party licenses](THIRD_PARTY_LICENSES.txt).
