# frith-wallet

Hold, send and receive Frith. The wallet for Windows and Linux.

![The wallet's overview, with sample figures](docs/overview.png)

Not independently audited. Don't keep more in it than you can afford to lose.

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

Before you confirm, the wallet has already done this:

- **It tried the payment** against every rule of the network. One that can't work is found while you
  still have the coins.
- **It looked up the address** in its encrypted list of addresses you paid. It says "First payment
  to this address" or how often you paid it. If a shop you know suddenly counts as new, ask
  it before you pay: a thief may have replaced the address.
- **It compared the address** with the ones you paid before, and warns when it only looks like one of
  them. Thieves make such addresses.
- **It checked for typing mistakes.** A mistyped address is refused.
- **It tells you if an exchange will see who sent the payment.**

Only the payment you were shown can be sent.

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

The wallet warns you when blocks come slowly, when a competing chain appears, or when it seems cut
off from the network. Wait with large payments until the warning is gone.

## Restore a wallet

Choose "Restore from secret words". The first four letters of each word are enough.

You can add a passphrase of your own to the words when you make a wallet. Both are then needed to
restore it. Nobody can recover a forgotten one.

## Several wallets

Press "Wallets", then "Add a wallet". Each one has its own words and password. The wallets share
nothing, and nobody can tell that they belong to one person.

## Exchange wallet

Exchanges only accept deposits from an exchange wallet, because they have to know who paid.

1. Make a new wallet and tick "Exchange wallet". It can't be changed later, and it can pay any
   exchange.
2. Move coins there from your ordinary wallet with a normal payment. Keep your savings in the
   ordinary one.
3. Pay the address the exchange gives you. It carries your customer number, so the exchange knows
   which account to credit.
4. Withdraw to any wallet you like.

The exchange sees the amount, your customer number and which exchange wallet paid. It doesn't see your
ordinary wallet, and nobody else sees anything. Two exchanges could compare what they see, so use a
separate exchange wallet for each if that matters to you. An ordinary wallet refuses to pay an
exchange, so you can't show it one by mistake.

An exchange may ask to see all payments of your exchange wallet. The wallet shows you what will be
shared and makes a file that only this exchange can read. It can't spend your coins with it. Sharing
can't be undone.

## How the wallet connects

The wallet always uses Tor, which passes everything through several relays so that nobody learns your
internet address. Inside Tor it encrypts each connection again with ML-KEM-1024 and AES-256-GCM,
which are made to withstand quantum computers. The payment itself is encrypted to the person you
pay. It also sends dummy messages at random times, so your traffic doesn't easily show when you pay.

It accepts only programs of the same network, asks several nodes for the chain and follows the one with
the most work, so a made-up chain doesn't fool it easily.

[The white paper](https://github.com/Frith-coin/frith-node/blob/main/docs/frith.pdf) explains each step.

## Where Tor is blocked

If Tor can't be reached within a minute, the wallet uses bridges by itself. A bridge is a Tor relay
that is not on the public list. The connection to it is disguised, so that it doesn't look like Tor.
The bridge sees your internet address, but not where your messages go or what they say.

**Your own bridges.** The ones that come with the wallet are public and may be blocked too. Get others
from [bridges.torproject.org](https://bridges.torproject.org), or from `@GetBridgesBot` on Telegram, and
add them to `bridges.txt`, one per line. Keep `lyrebird` beside the wallet, since it makes the
disguise.

**Bridges only.** If using Tor could get you into trouble, don't let the program try the direct way at all. Start it
from a terminal like this, and it uses bridges only:

    set FRITH_TOR=bridges                 Windows, Command Prompt
    frith-wallet.exe

    FRITH_TOR=bridges ./frith-wallet      Linux

A disguise makes Tor harder to recognize, not impossible.

## Files

Your wallet is `wallet.key` in `%APPDATA%\Frith` or `~/.frith`, encrypted with your password.

## Update

Close the wallet and copy the files of the new download over the old ones. Your coins, address, words
and password stay the same. If you added lines to `bridges.txt`, keep your copy.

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
