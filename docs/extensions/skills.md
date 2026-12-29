# Skills

A skill is an Agent Skills folder: a `SKILL.md` with frontmatter and
instructions, plus optional references, assets and scripts. Hutch reads
skills from four layers, highest first: the workspace (`.hutch/skills/`), the
user (`~/.hutch/skills/`), app data (`<app-data>/skills/`) and built-in. This
page covers the managed installs added in phase 3; the loader, progressive
catalog and first-use gate are in [../creator-skills-mcp.md](../creator-skills-mcp.md).

## What Hutch reads

- `name`, `description`, `version`, `allowed-tools`, `when_to_use`,
  `triggers`, `required_mcps`, `preferred_capabilities`, `autonomy_defaults`,
  and now `permissions` (as zeroclaw-skills writes it). Block scalars such as
  `description: >-` with indented lines are read as one line.
- Unknown keys (`tags`, `author`, `license`, `category`, `metadata`) are
  ignored. ClawHub's `requires` metadata is not read.
- Nothing a skill says grants anything. Declared tools are offered only if
  the assistant was granted them; `permissions` are shown at review and grant
  nothing; `required_mcps` are checked and reported as `missing_connectors`,
  never installed or connected.

## Installing from a source

A source is an `https` git repository and a reference (a full commit id,
branch or tag). Hutch fetches it with git into a bare repository it owns,
reads the tree and the files it needs straight from git's objects, and throws
the repository away. There is no checkout, so no hooks, filters, attributes or
symlinks are applied; the person's own git config and the repository's config
are ignored; files over 512 KiB are not downloaded; redirects are not followed;
git never prompts for credentials. git must be installed.

1. `POST /v1/skills/catalog {repo, reference}` lists the folders that hold a
   `SKILL.md`, each marked `unverified`.
2. `POST /v1/skills/install/stage {repo, reference, folder}` checks the folder
   and, if nothing is refused, stages it and answers the review:
   - refused, with a reason each: a symlink, a submodule, a path that leaves
     the folder, a program binary, an archive (archives are not unpacked),
     more than 64 files, a file over 512 KiB, more than 1 MiB in all, no
     `SKILL.md`, frontmatter or `skill.json` that does not parse, a script
     without an allowed interpreter;
   - flagged, for the person to judge: text that asks to skip approvals,
     ignore earlier instructions, pipe a download into a shell or run as an
     administrator;
   - `action`: `install`, `update`, `already_installed`, `not_managed` (a
     folder Hutch did not install already has this id) or `replaces_builtin`;
   - `shadowed_by`: the workspace or user layer holds the same id, so that copy
     would be the one used;
   - for an update, `diff`: files added, removed and changed, with removed and
     added lines for text files.
3. `POST /v1/skills/install/{stage}/commit {digest}` installs exactly the
   reviewed files. A new skill starts switched off; enabling it and the
   first-use gate are the person's steps, as before.

Installed files are written with ordinary permissions: nothing is marked
executable, whatever its mode upstream.

## What Hutch owns

`<app-data>/skills/managed.json` records each skill Hutch installed: the
source, folder, commit, digest, file hashes and up to five earlier versions.
Only those skills can be updated, rolled back or removed through Hutch. A
folder the person made or copied in answers `409 not_managed` and is never
written or deleted. Staging, earlier versions and the journal live under
`<app-data>/skills/.hutch/`, which discovery skips.

- `POST /v1/skills/{id}/update` fetches the recorded source again and stages
  it; commit it as above.
- `POST /v1/skills/{id}/rollback` puts back the version before.
- `DELETE /v1/skills/{id}` removes the skill and its kept versions.
- `GET /v1/skills/managed` shows each installed skill, whether its files were
  changed outside Hutch, and any shadowing layer.

Every change is a sequence of folder renames written to a journal first. If
Hutch stops part way, `GET /v1/skills/recovery` lists the change with the
moves done, other changes answer `409 recovery_needed`, and
`POST /v1/skills/recovery/{op} {action}` finishes or undoes it.

## Scripts

Every script runs as at least `execute` whatever `skill.json` declares (send,
pay and sign stay as declared), so it goes through policy as running code.
It needs an interpreter from `python3`, `python`, `node`, `sh`, `bash`, `ruby`
and `perl` (named in `skill.json` or implied by the extension), runs from a
cleared environment with only the pass-through names, `HUTCH_SKILL_ID`,
`HUTCH_SKILL_DIR` and `HUTCH_WORKSPACE`, is killed with everything it started
after 120 seconds, and keeps at most 1 MiB of output.

## Signed sources

A source is `signed` when the fetched commit carries an SSH signature (git's
`gpg.format=ssh`) from a key in `<app-data>/skills/allowed_signers`, which
`/v1/skills/trust` keeps. git and ssh-keygen check it; the catalog shows
`trust: signed` and `signed_by`, and so does the review. Anything else is
`unverified`. Only public keys are kept; [signing.md](signing.md) says who
holds the private key. A signature says who published the commit, not that
the skill is safe: the review and the first-use gate still apply.

## Sources

`GET /v1/extensions/sources` lists the sources Hutch knows. Only the Hutch
catalog, signed by Kevin's key, is on by default (ADR decision 2), and it is
not published yet. `zeroclaw-skills` is offered, off, `unverified`. ClawHub
is listed as not supported.

## Not built yet

- ClawHub packages, which come as zip archives; no zip reader is approved.
- The Hutch catalog itself, which waits for Kevin's catalog key.
