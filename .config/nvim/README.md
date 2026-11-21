# Neovim config

C/C++ and Rust with the built-in LSP client (no lspconfig), tuned for Linux
kernel trees. Requires Neovim 0.12+.

Symlinked to `~/.config/nvim` by `install.sh` — don't copy the files. Plugins
bootstrap on first launch, or `nvim +PlugInstall +qall`.

Press `Space` and pause briefly to display the available keybindings with
Which-key.

Treesitter never downloads parsers during startup. Run `:TSInstallCore` once
after installing the plugins, and `:TSUpdate` when updating Treesitter.

## Keys

| | |
|---|---|
| `Space p` / `Space ff` | find files with FZF |
| `Space fg` / `Space sg` / `Space /` | Git files / grep / grep |
| `Space fb` / `Space fr` | buffers / recent files |
| `Space ft` / `C-/` | toggle the current project's terminal |
| `Space ac` / `Space al` / `Space aa` | toggle Codex / Claude / choose agent |
| `Ctrl-;` | toggle the current project's agent from code or terminal |
| `Space sb` / `Space sB` | lines in current / all open buffers |
| `Space sw` | grep word under cursor |
| `Space sh` / `Space sk` | help tags / keymaps |
| `Space sc` / `Space sC` | command history / available commands |
| `Space sr` | project search and replace with live diff preview |
| `Space e` / `Space fe` | NERDTree toggle / reveal current file |
| `Space bn` / `Space bp` / `Space bq` | next / previous / close buffer |
| `[h` / `]h` / `[H` / `]H` | previous / next / first / last Git hunk |
| `Space ghs` / `Space ghr` / `Space ghp` | stage / reset / preview Git hunk |
| `Space ghb` / `Space ghB` | blame current line / buffer |
| `Space ghS` / `Space ghd` | stage buffer / diff buffer |
| `ih` | Git hunk text object in visual/operator mode |
| `[f` / `]f` / `[F` / `]F` | previous / next function start / end |
| `[c` / `]c` / `[C` / `]C` | previous / next class start / end |
| `[o` / `]o`, `[s` / `]s`, `[z` / `]z` | loops, scopes, folds |
| `;` / `,` | repeat / reverse the last character or structural movement |
| arrows or `C-h/j/k/l` | move between windows |
| terminal `C-h/j/k/l` / `Esc Esc` | move between windows / leave terminal mode |
| `gd` `gD` `gr` `gI` `gy` | definition, declaration, references, implementation, type |
| `K` | hover documentation |
| `gK` / insert `C-k` | signature help |
| `Space cr` / `Space ca` | rename / code actions |
| `Space cl` | attached LSP clients and roots |
| `[d` / `]d` / `Space sd` | previous / next / location-list diagnostics |
| `Space xx` / `Space xX` | toggle current-buffer / workspace diagnostics in Trouble |
| `Space cs` / `Space cS` | document symbols / LSP locations in Trouble |
| `Space xL` / `Space xQ` | location / quickfix list in Trouble |
| `Space f` | format — visual mode formats the selection only |
| `Tab` / `S-Tab` / `CR` | completion: next, previous, accept selected item |
| `C-Space` | request completion / inspect a suggestion's documentation |
| insert `C-e` | dismiss completion and information popups; stay in insert mode |
| `Space n` / `Space uh` | message/notification history |
| `]q` `[q` `Space qf` | quickfix next, previous, open |
| `Space qs` / `Space qS` | restore current-project session / select session |
| `Space ql` / `Space qd` | restore latest session / disable saving this session |

The old `C-p` file picker, `C-n` tree toggle, `gi` implementation, and
`Space rn` rename bindings remain available as compatibility aliases.

Sessions are saved automatically on exit after at least one real file has been
opened. They are scoped by working directory and Git branch; terminal and help
buffers are not saved.

Native `:s` and `:%s` commands preview substitutions inline as they are typed.
Grug Far extends that workflow across files and applies nothing until its
replace action is explicitly invoked.

## Agent panes

`:Agent [name] [args]` toggles an agent pane on the right, or opens the picker
when no name is given. `Ctrl-;` toggles the focused or last-used agent from code
or terminal, showing the picker on first use. Hiding a pane keeps its session
running. `Ctrl-/` toggles the separate build shell.
Config reloads preserve these sessions.

Customize commands through `vim.g.agent_commands` in
`~/.config/nvim-local/init.lua`. Arguments apply when starting a new process.

## How the server finds your project

| Language | Project | Root |
|---|---|---|
| C/C++ | kernel tree | `Kbuild` + `Kconfig` + `MAINTAINERS` at the root |
| C/C++ | anything else | nearest `compile_commands.json`, `.clangd`, or `.git` |
| Rust | Cargo | nearest `Cargo.toml`, searched upward **from the file**, not the cwd |
| either | no match | a detector from the machine-local config (takes precedence) |

clangd needs a `compile_commands.json` — see the repo README for how to
generate one per build system.

On Linux, we use the repo's defaults when present; otherwise we use our own.

macOS uses native clangd configuration.

Reload with `:source $MYVIMRC` and `:ClangdRestart`.

In a kernel tree clangd starts with `--header-insertion=never` and is rooted at
the tree. Build the tree, then `:KernelCCDB [objdir]` (or `bin/kernel-ccdb`)
and `:LspRestart`. Pass the objdir for `O=` builds.

## Machine-local config

`init.lua` loads `~/.config/nvim-local/init.lua` last, if present. It lives
outside this repo so work machines can register private detectors:

```lua
_G.cpp_project_detectors   -- dir -> nil | { root, bin, header_insertion }
_G.rust_project_detectors  -- dir -> nil | { root, cmd, cmd_cwd, settings }
_G.clangd_extra_candidates -- absolute clangd paths when none is on PATH
```

First detector to return a table wins; built-in detection is the fallback.
Rust detectors can replace `cmd` and `settings` too, since a non-Cargo build
needs a different server invocation.

## File map

`init.lua`, top to bottom: version guard, plugins, editor options, colorscheme
and UI plugins, NERDTree/fzf/quickfix keys, `on_attach` and LSP keys,
rust-analyzer resolver + detectors + autocmd, nvim-cmp, clangd resolver +
kernel detection + autocmd, `:KernelCCDB`, machine-local loader.

Completion and popup behavior live in `lua/dotfiles/completion.lua`.
