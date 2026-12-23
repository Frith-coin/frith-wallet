# frith-wallet

Hold, send and receive Frith. The wallet for Windows and Linux.

![The wallet's overview, with sample figures](docs/overview.png)

Not independently audited. Use it with test coins only.

## Start

Download it from [Releases](https://github.com/Frith-coin/frith-wallet/releases), unpack it and keep the
files together.

1. Open `frith-wallet.exe` on Windows, or run `./frith-wallet` on Linux.
2. Choose a password.
3. Write the 36 secret words on paper.

Anyone with the words can take your coins, and without them a lost computer means lost coins.
Nobody from Frith will ever ask for them.

The wallet connects through Tor by itself. The first start takes a little longer.

## Pay someone

Paste the address, enter the amount and check the payment. Payments can't be undone, so compare
the highlighted parts of the address with the person you are paying.

![The wallet warns that an address only looks like one paid before](docs/lookalike.png)

The wallet tells you when you pay an address for the first time, and warns you when one looks
like an address you paid before but isn't the same.

The wallet is free. Each payment has a small network fee, which goes to the miner who puts it in
a block. It is 0.001 coin. When the network is busy the wallet offers more by itself, at most
0.05. You can pay more to go first, and speed up a payment that is still waiting. Speeding up
never pays twice.

**Many small amounts.** One payment can spend two received amounts. If yours needs more, as it may
after mining, the wallet offers "Join coins". It pays your coins together inside your wallet, block
by block, and then shows your payment for review. Each step costs the network fee.

## Get paid

Copy your address from "Receive". The full address is long. Publish it once, for a small fee, to
get a short one.

A new payment shows how many blocks it has. It is final after ten, or more for a large amount.
Then undoing it would cost far more than it is worth.

## Restore a wallet

Choose "Restore from secret words". The first four letters of each word are enough.

You can add a passphrase of your own to the words when you make a wallet. Both are then needed to
restore it. Nobody can recover a forgotten one.

## Several wallets

Press "Wallets", then "Add a wallet". Each one has its own words and password. The wallets share
nothing, and nobody can tell that they belong to one person.

## Exchange wallet

Exchanges only accept deposits from an exchange wallet. Tick "Exchange wallet" when you make
one; it can't be changed later. It can pay any exchange, and only the exchange you pay sees which
wallet sent the coins. Move coins there from your ordinary wallet with a normal payment, and keep
your savings in the ordinary one.

An exchange may ask to see all payments of your exchange wallet. The wallet shows you what will be
shared and makes a file that only this exchange can read. It can't spend your coins with it.

## Where Tor is blocked

The wallet tries bridges by itself. To use your own, add them to `bridges.txt`, one per line.

## Files

Your wallet is `wallet.key` in `%APPDATA%\Frith` or `~/.frith`, encrypted with your password. On
the test network the folder is `Frith-test` or `.frith-test`.

## Report a problem

Open an [issue](https://github.com/Frith-coin/frith-wallet/issues). Say what you did, what happened and
which system you use. Never post your secret words, your password, `wallet.key` or a `.seed`
file. Report security problems privately, on the
[Security](https://github.com/Frith-coin/frith-wallet/security) tab.

## Build

```sh
cargo build --release --locked
```

Windows needs GCC on `PATH`. Linux needs a C compiler, pkg-config and `libssl-dev`. Shared
code and documents are in [frith-node](https://github.com/Frith-coin/frith-node).

## License

MIT. [Credits](CREDITS.md), [third-party licenses](THIRD_PARTY_LICENSES.txt).
