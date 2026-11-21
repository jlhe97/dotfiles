local M = {}

function M.setup_noice(noice)
  -- Noice retains automatic-signature callbacks across config reloads.
  vim.api.nvim_create_augroup('noice_lsp_signature', { clear = true })
  noice.setup({
    lsp = {
      signature = { auto_open = { enabled = false } },
    },
    views = {
      hover = { size = { max_width = 60, max_height = 8 } },
    },
    presets = {
      command_palette = true,
      bottom_search = true,
      long_message_to_split = true,
    },
  })
end

function M.setup_cmp(cmp)
  cmp.setup({
    preselect = cmp.PreselectMode.None,
    view = { docs = { auto_open = false } },
    window = {
      completion = { max_height = 8 },
      documentation = { max_width = 60, max_height = 8 },
    },
    formatting = {
      fields = { 'abbr', 'kind' },
      format = function(_, item)
        local width = math.max(12, math.min(40, vim.api.nvim_win_get_width(0) - 16))
        if vim.fn.strdisplaywidth(item.abbr) > width then
          local abbr = vim.fn.strcharpart(item.abbr, 0, width, 1)
          local budget = width - vim.fn.strdisplaywidth('…')
          while vim.fn.strdisplaywidth(abbr) > budget do
            abbr = vim.fn.strcharpart(abbr, 0, vim.fn.strchars(abbr, 1) - 1, 1)
          end
          item.abbr = abbr .. '…'
        end
        return item
      end,
    },
    snippet = {
      expand = function(args)
        vim.fn['vsnip#anonymous'](args.body)
      end,
    },
    mapping = cmp.mapping.preset.insert({
      ['<C-b>'] = cmp.mapping.scroll_docs(-4),
      ['<C-f>'] = cmp.mapping.scroll_docs(4),
      ['<C-Space>'] = cmp.mapping(function()
        if cmp.visible() then
          if not cmp.get_selected_entry() then
            cmp.select_next_item({ behavior = cmp.SelectBehavior.Select })
          end
          cmp.open_docs()
        else
          cmp.complete()
        end
      end, { 'i' }),
      ['<C-e>'] = cmp.mapping(function()
        cmp.abort()
        pcall(vim.cmd, 'NoiceDismiss')
      end, { 'i' }),
      ['<CR>'] = cmp.mapping.confirm({ select = false }),
      ['<Tab>'] = cmp.mapping(function(fallback)
        if cmp.visible() then
          cmp.select_next_item({ behavior = cmp.SelectBehavior.Select })
        elseif vim.fn['vsnip#jumpable'](1) == 1 then
          vim.fn.feedkeys(vim.api.nvim_replace_termcodes('<Plug>(vsnip-jump-next)', true, true, true), '')
        else
          fallback()
        end
      end, { 'i', 's' }),
      ['<S-Tab>'] = cmp.mapping(function(fallback)
        if cmp.visible() then
          cmp.select_prev_item({ behavior = cmp.SelectBehavior.Select })
        elseif vim.fn['vsnip#jumpable'](-1) == 1 then
          vim.fn.feedkeys(vim.api.nvim_replace_termcodes('<Plug>(vsnip-jump-prev)', true, true, true), '')
        else
          fallback()
        end
      end, { 'i', 's' }),
    }),
    sources = cmp.config.sources({
      { name = 'nvim_lsp' },
      { name = 'vsnip' },
      { name = 'buffer' },
    }),
  })
end

return M
