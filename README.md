# dotfiles

[![CI](https://github.com/jlhe97/dotfiles/actions/workflows/test.yml/badge.svg)](https://github.com/jlhe97/dotfiles/actions/workflows/test.yml)

Kernel-development setup for macOS, Ubuntu, Fedora and Arch: zsh, tmux, neovim +
clangd, and a local mail stack (mbsync + notmuch + neomutt) wired for
`git send-email` / `b4`.

Committed files are symlinked into `$HOME`. Machine-specific files are generated
there as **real files**, never symlinked, so a `$HOME` backup actually carries them.

## New machine

```sh
git clone https://github.com/jlhe97/dotfiles.git ~/dotfiles
cd ~/dotfiles
./install.sh --name "Your Name" --email "you@example.com"   # --name/--email required together

mail-pass --store          # app password -> OS secret store
mail-pass --check
mail-sync                  # first pull, slow
mail-timer                 # optional: sync every 5 min
```

`install.sh` is idempotent: it skips installed packages, leaves correct symlinks
alone, and rewrites `~/.neomutt/local.rc` when the identity or mail path changes.
The clone path is recorded in the symlinks — if you move the repo, re-run it.

```sh
./uninstall.sh --skip-packages   # remove symlinks, no package prompt
```

Uninstall never deletes the generated files in `$HOME`; it lists them instead.

## Mail

Mail is kernel-only and local: `mbsync` maps the server's `Kernel` folder to
`~/Mail/<provider>-kernel/INBOX` and `Kernel/Sent` to the local `Sent` folder.
It never syncs personal Inbox, Sent, or other folders. `notmuch` indexes only
this separate store, and NeoMutt reads that database. No live IMAP.

Create `Kernel` on the server and route netdev/io-uring mail there before the
first sync. The sync creates `Kernel/Sent` for sent copies. Existing mail in
`~/Mail/<provider>`, its index, and the old `~/.cache/neomutt` are left untouched;
switching configurations does not remove those personal-mail copies.

Re-run `./install.sh` on existing machines to migrate their generated configs.
`mail-sync` refuses legacy sync configs or an index pointing at the old store.

| Command | |
|---|---|
| `mutt` | sync, open neomutt, sync again on exit |
| `mail-sync` | sync the provider's kernel channels, then index fetched mail |
| `mail-pass --store` | store or rotate the app password |
| `mail-pass --check` | is a secret present, and in which backend |
| `mail-timer` | install the periodic-sync timer (launchd / systemd `--user`) |

The provider lives in `bin/mail-provider` (Fastmail by default); override any
value in `~/.config/dotfiles/mail.conf`, including `MAIL_FOLDER` (default `Kernel`),
`MAIL_SENT_FOLDER` (default `$MAIL_FOLDER/Sent`), and `MAIL_DIR`. Re-run the installer
after changing those values. If the provider is unreachable directly,
`install.sh` detects it and puts an stunnel bridge on loopback.

## Patches

`install.sh` configures `sendemail.*` and a URL-scoped credential helper that
reads the same secret as mbsync. Patches go out unsigned:
`b4.send-no-patatt-sign` is set, because `b4 send` fails outright without a
usable patatt.

- `upstream-report --repo ~/src/linux --output-dir DIR`: mail/B4 report, status, and JSON for the previous 14 UTC days; `--since`/`--until` override dates; Cargo builds on first use.
- `~/.config/upstream-report/config.json`: optional `repositories`, `identities`, `watched_message_ids`, and `annotations` (`note`, `state: "closed"`); enables `mail-sync` view refresh.
- Upstream views: Activity, Unread, Waiting, Feedback; counts are messages; review mail-based report drafts before posting.

## Kernel & C/C++

clangd needs a `compile_commands.json` per project:

| Project | |
|---|---|
| Linux kernel | `make compile_commands.json` after a build, or `kernel-ccdb [path] [objdir]` / `:KernelCCDB [objdir]` in nvim, then `:LspRestart` |
| CMake | automatic (`CMAKE_EXPORT_COMPILE_COMMANDS=ON`); `ln -s build/compile_commands.json .` once |
| Make | `bear -- make` |

For an `O=` build pass the objdir — that's where the `.cmd` files are. Also read
from `$KERNEL_OBJDIR` / `vim.g.kernel_objdir`.

`.config/clangd/config.yaml` strips the kernel's GCC-only flags and adds
`-Wno-error`; without it clang hits its 19-error limit on those flags and
silently truncates diagnostics for the whole file.

On Linux, we use the repo's defaults when present; otherwise we use our own.

nvim detects a kernel tree (`Kbuild` + `Kconfig` + `MAINTAINERS`) and switches
clangd to `--header-insertion=never`, roots it at the tree, formats with the
in-tree `.clang-format` on `<leader>f` (visual mode formats the selection only),
and adds `.cache/` to `.git/info/exclude`.

### Non-Cargo, non-CMake projects

`init.lua` loads `~/.config/nvim-local/init.lua` last, which can extend:

```lua
_G.cpp_project_detectors   -- dir -> nil | { root, bin, header_insertion }
_G.rust_project_detectors  -- dir -> nil | { root, cmd, cmd_cwd, settings }
```

First detector to return a table wins; built-in detection is the fallback.

## git sl

`git sl` (`bin/git-sl`) is a Sapling-smartlog look-alike in plain git: each
stack of your commits drawn off the public commit it sits on, plus HEAD (`@`)
and the upstream tip, with the public history between them elided (`╷`).
Public means `origin/HEAD` unless set per repo — in a kernel tree with
maintainer remotes:

```sh
git config sl.public 'origin/* axboe/*'
```

## Machine-local, not in this repo

- `~/.config/nvim-local/init.lua` — nvim project detectors
- `~/.config/dotfiles/mail.conf` — mail-provider overrides
- `install.local` — site-specific installer settings (e.g. a proxy)
- generated by `install.sh` into `$HOME`: `.zshrc.local`, `.neomutt/local.rc`,
  `.mbsyncrc`, `.notmuch-config`, `.signature`

## Layout

`.zshrc` · `.tmux.conf` (cross-platform clipboard) · `.vimrc` / `.vimrc.plug` ·
`.neomuttrc` (notmuch vfolders, patch highlighting, vim keys) ·
`.config/nvim/init.lua` (LSP, nvim-cmp, NERDTree, fzf) ·
`.config/clangd/config.yaml` · `bin/` (see above, plus `kernel-ccdb`)

## Testing

```sh
bats tests/
shellcheck install.sh uninstall.sh bin/*
docker compose run --rm ubuntu   # or: fedora
```

CI runs shellcheck, unit tests on Ubuntu/Fedora/macOS, and full-install e2e on
Ubuntu, Fedora, Arch and macOS, plus a bridge-mode run.
