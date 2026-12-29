# Signing keys

ADR decision 4: Kevin holds the signing keys, offline, on his own machine.
Hutch keeps only public keys. No private key goes into this repository, a
pull request, CI, the daemon's app-data, or any Claude session, and every
step on this page that touches a private key is done by Kevin by hand.

There are two keys, because ZeroClaw and git sign in different formats.

| Key | Signs | Format | Hutch keeps | Added with |
|---|---|---|---|---|
| Plugin key | Plugin manifests (`publisher_key`, `signature`, signed `wasm_sha256`) | Ed25519, PKCS#8 | the hex public key, in `<app-data>/plugins/trust.json` and ZeroClaw's `trusted_publisher_keys` | `POST /v1/plugins/trust {publisher_key, label}` |
| Catalog key | Commits of the Hutch catalog repository | SSH Ed25519 | the `ssh-ed25519 …` public key, in `<app-data>/skills/allowed_signers` | `POST /v1/skills/trust {principal, public_key}` |

## Where the private keys live

- In a password manager or on a hardware key, with one offline backup
  (for example an encrypted USB drive kept elsewhere).
- Outside every git checkout. Never in `.env`, a CI secret, or a file Hutch
  or ZeroClaw reads.
- An SSH key on a hardware key (`ssh-keygen -t ed25519-sk`) is the strongest
  choice for the catalog key; ZeroClaw's plugin key has to be a file, so keep
  it encrypted at rest and only decrypt it to sign.

## Plugin key (on Kevin's machine)

ZeroClaw ships the signer as an example in its own source, so the bytes it
signs are the bytes the host checks. From a checkout of the pinned commit
`6c78ba59bce6a3d5079cf0c0310488770e264ad4`:

```sh
cargo run -p zeroclaw-plugins --example sign_manifest -- keygen ~/.keys/hutch-plugins.pk8
```

It prints the hex public key. Add it to Hutch:

```sh
curl -s -X POST http://127.0.0.1:$PORT/v1/plugins/trust \
  -H "Authorization: Bearer $TOKEN" \
  -d '{"publisher_key":"<hex public key>","label":"Kevin plugin key"}'
```

To bring a package into the Hutch catalog, review its manifest (capabilities,
`permissions`, `[egress] hosts`) and its source, then sign it:

```sh
cargo run -p zeroclaw-plugins --example sign_manifest -- \
  sign pkg/manifest.toml signed/manifest.toml \
  --key ~/.keys/hutch-plugins.pk8 --payload pkg/<name>.wasm
cp pkg/<name>.wasm signed/
(cd signed && zip -r ../<name>-<version>.zip .)
```

Publish the zip and its SHA-256 in the Hutch catalog's `registry.json`.
ZeroClaw then installs it only if the zip digest, the manifest signature and
the signed `wasm_sha256` all match. Upstream's registry packages are unsigned
today, so under Hutch's strict setting they install only after this step.

## Catalog key (on Kevin's machine)

```sh
ssh-keygen -t ed25519 -C "hutch-catalog" -f ~/.keys/hutch-catalog
git -C hutch-catalog config gpg.format ssh
git -C hutch-catalog config user.signingkey ~/.keys/hutch-catalog.pub
git -C hutch-catalog config commit.gpgsign true
```

Add the public key to Hutch:

```sh
curl -s -X POST http://127.0.0.1:$PORT/v1/skills/trust \
  -H "Authorization: Bearer $TOKEN" \
  -d "{\"principal\":\"kevin\",\"public_key\":\"$(cut -d' ' -f1,2 ~/.keys/hutch-catalog.pub)\"}"
```

A skill source whose fetched commit carries a good signature from that key
shows `trust: signed` and `signed_by: kevin` in the catalog and the review.
Hutch checks with git and ssh-keygen; a machine without ssh-keygen shows
every source as `unverified`.

## Replacing a key

If a key is lost or may be exposed, remove its public half
(`DELETE /v1/plugins/trust/{key}` or `DELETE /v1/skills/trust/{principal}`),
make a new key, add its public half, and sign the catalog again. Removing the
plugin key makes ZeroClaw refuse every plugin it signed from the next
command on.
