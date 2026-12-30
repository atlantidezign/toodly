# Embedded word lists

- `en.txt`, `it.txt`: the English and Italian [BIP-39](https://github.com/bitcoin/bips/tree/master/bip-0039) lists (2048 words each, MIT), used by the passphrase generator. 11 bits of entropy per word.
- `common.txt`: the entries of 4 characters or more of *10k-most-common.txt* from [SecLists](https://github.com/danielmiessler/SecLists) (MIT, Copyright (c) 2018 Daniel Miessler), used to warn about a common master password.
