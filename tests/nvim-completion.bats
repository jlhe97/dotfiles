#!/usr/bin/env bats

setup() {
  export NVIM_TEST_PLUGIN_DIR="${NVIM_TEST_PLUGIN_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/nvim/plugged}"
  local missing=""
  if ! command -v nvim >/dev/null; then
    missing="Neovim is not installed"
  elif ! nvim --headless -u NONE '+if !has("nvim-0.12") | cquit | endif' +qa >/dev/null 2>&1; then
    missing="Neovim 0.12 is required"
  else
    local plugin
    for plugin in nvim-cmp noice.nvim nui.nvim; do
      if [ ! -d "$NVIM_TEST_PLUGIN_DIR/$plugin/lua" ]; then
        missing="Missing plugin: $plugin"
        break
      fi
    done
  fi
  if [ -n "$missing" ]; then
    if [ "${NVIM_TEST_REQUIRED:-0}" = 1 ]; then
      printf '%s\n' "$missing"
      return 1
    fi
    skip "$missing"
  fi
  export NVIM_TEST_SCRIPT="$BATS_TEST_DIRNAME/nvim-completion.lua"
}

check_completion() {
  NVIM_COMPLETION_CASE="$1" run nvim --headless -i NONE -u NONE \
    -c 'lua dofile(vim.env.NVIM_TEST_SCRIPT)'
  printf '%s\n' "$output"
  [ "$status" -eq 0 ]
}

@test "completion labels respect display width and preserve combining characters" {
  check_completion labels
}

@test "completion navigation leaves text unchanged until explicit acceptance" {
  check_completion selection
}

@test "completion documentation follows selection and stays dismissed after late resolution" {
  check_completion documentation
}

@test "Noice reload removes automatic signature callbacks and keeps manual help" {
  check_completion reload
}
