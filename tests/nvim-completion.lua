local test_path = vim.fn.fnamemodify(debug.getinfo(1, 'S').source:sub(2), ':p')
local repo = vim.fs.dirname(vim.fs.dirname(test_path))
for _, plugin in ipairs({ 'nvim-cmp', 'noice.nvim', 'nui.nvim' }) do
  vim.opt.runtimepath:append(vim.env.NVIM_TEST_PLUGIN_DIR .. '/' .. plugin)
end
local completion = dofile(vim.env.NVIM_COMPLETION_MODULE
  or repo .. '/.config/nvim/lua/dotfiles/completion.lua')
local cmp = require('cmp')
completion.setup_cmp(cmp)

local function await(condition, message)
  local deadline = vim.uv.hrtime() + 2e9
  while not condition() do
    assert(vim.uv.hrtime() < deadline, message)
    coroutine.yield()
  end
end

local function settle()
  for _ = 1, 5 do coroutine.yield() end
end

local function press(keys)
  vim.api.nvim_input(keys)
  settle()
end

local pending = {}
local items = {
  { label = 'test_a' },
  { label = 'test_b' },
  { label = 'test_c' },
}
cmp.register_source('completion_test', {
  complete = function(_, _, callback)
    callback({ items = vim.deepcopy(items), isIncomplete = false })
  end,
  resolve = function(_, item, callback)
    pending[item.label] = function()
      if item.label ~= 'test_c' then
        item.documentation = (item.label .. ' documentation\n'):rep(12)
      end
      callback(item)
    end
  end,
})
cmp.setup.buffer({ sources = { { name = 'completion_test' } }, completion = { autocomplete = false } })

local function menu()
  press('<C-Space>')
  await(cmp.visible, 'completion menu did not open')
  assert(cmp.get_selected_entry() == nil, 'completion was preselected')
  assert(not cmp.visible_docs(), 'documentation opened automatically')
end

local function resolve(label)
  await(function() return pending[label] ~= nil end, 'no resolution request for ' .. label)
  local callback = pending[label]
  pending[label] = nil
  callback()
  settle()
end

local tests = {}

function tests.labels()
  local format = cmp.get_config().formatting.format
  for _, window_width in ipairs({ 28, 80 }) do
    vim.o.columns = window_width
    local budget = window_width == 28 and 12 or 40
    for _, ambiwidth in ipairs({ 'single', 'double' }) do
      vim.o.ambiwidth = ambiwidth
      for _, label in ipairs({ ('a'):rep(50), ('界'):rep(50), ('🙂'):rep(50), ('é'):rep(50) }) do
        local result = format(nil, { abbr = label }).abbr
        assert(vim.fn.strdisplaywidth(result) <= budget,
          'label exceeds ' .. budget .. ' display columns: ' .. result)
        assert(result:sub(-#'…') == '…', 'truncated label lost its ellipsis')
        local prefix = result:sub(1, #result - #'…')
        assert(label:sub(1, #prefix) == prefix, 'truncation changed the prefix')
        if label:find('́', 1, true) then
          assert(result == ('é'):rep(budget - vim.fn.strdisplaywidth('…')) .. '…',
            'truncation split a combining sequence')
        end
      end
      assert(format(nil, { abbr = 'short' }).abbr == 'short', 'short label was changed')
    end
  end
end

function tests.selection()
  menu()
  press('<CR>')
  assert(vim.deep_equal(vim.api.nvim_buf_get_lines(0, 0, -1, false), { '', '' }),
    'Enter accepted an unselected completion')
  press('<C-e>')
  menu()
  press('<Tab>')
  local first = cmp.get_selected_entry()
  assert(first, 'Tab did not select a completion')
  assert(vim.api.nvim_get_current_line() == '', 'Tab inserted completion text')
  press('<Tab>')
  assert(cmp.get_selected_entry() ~= first, 'Tab did not advance')
  assert(vim.api.nvim_get_current_line() == '', 'navigation inserted completion text')
  press('<S-Tab>')
  assert(cmp.get_selected_entry() == first, 'Shift-Tab did not return to the first item')
  resolve(first.completion_item.label)
  press('<CR>')
  await(function() return vim.api.nvim_get_current_line() == first.completion_item.label end,
    'Enter did not accept the selected completion')
  assert(not cmp.visible(), 'acceptance left the menu open')
  assert(vim.fn.mode() == 'i', 'acceptance left insert mode')
end

function tests.documentation()
  menu()
  press('<C-Space>')
  local first = cmp.get_selected_entry().completion_item.label
  assert(vim.api.nvim_get_current_line() == '', 'documentation request inserted text')
  assert(not cmp.visible_docs(), 'unresolved documentation was displayed')
  press('<Tab>')
  local second = cmp.get_selected_entry().completion_item.label
  await(function() return pending[second] ~= nil end, 'new selection was not resolved')
  resolve(first)
  assert(not cmp.visible_docs(), 'stale documentation was displayed')
  resolve(second)
  await(cmp.visible_docs, 'resolved documentation did not open')
  local docs = cmp.core.view.docs_view.window
  local text = table.concat(vim.api.nvim_buf_get_lines(docs:get_buffer(), 0, -1, false), '\n')
  assert(text:find(second, 1, true) and not text:find(first, 1, true), 'wrong documentation was displayed')
  assert(vim.api.nvim_win_get_height(docs.win) <= 8, 'documentation exceeded its height limit')
  assert(vim.api.nvim_win_get_width(docs.win) <= 60, 'documentation exceeded its width limit')
  press('<C-e>')
  assert(not cmp.visible() and not cmp.visible_docs(), 'dismissal left popups open')
  assert(vim.fn.mode() == 'i', 'dismissal left insert mode')
  menu()
  press('<C-Space>')
  local delayed = cmp.get_selected_entry().completion_item.label
  press('<C-e>')
  resolve(delayed)
  assert(not cmp.visible() and not cmp.visible_docs(), 'late resolution reopened dismissed popups')
  menu()
  press('<Tab><Tab><Tab><C-Space>')
  assert(cmp.get_selected_entry().completion_item.label == 'test_c', 'empty-documentation item was not selected')
  resolve('test_c')
  assert(cmp.visible() and not cmp.visible_docs(), 'empty documentation opened a popup or closed completion')
end

function tests.reload()
  local noice_config = require('noice.config')
  local requests = {}
  vim.lsp.buf_request = function(_, method)
    requests[#requests + 1] = method
    return {}
  end
  noice_config.setup({ lsp = { signature = { auto_open = { enabled = true } } } })
  assert(#vim.api.nvim_get_autocmds({ group = 'noice_lsp_signature' }) > 0,
    'fixture did not register automatic signature callbacks')
  for _ = 1, 2 do
    completion.setup_noice(noice_config)
    assert(#vim.api.nvim_get_autocmds({ group = 'noice_lsp_signature' }) == 0,
      'reload retained automatic signature callbacks')
    vim.lsp.buf.signature_help()
    assert(requests[#requests] == 'textDocument/signatureHelp', 'manual signature help was disabled')
  end
end

local function fail(message)
  io.stderr:write(tostring(message) .. '\n')
  vim.cmd('cquit 1')
end

local task = coroutine.create(function()
  if vim.env.NVIM_COMPLETION_CASE ~= 'labels' and vim.env.NVIM_COMPLETION_CASE ~= 'reload' then
    vim.api.nvim_input('i')
    await(function() return vim.fn.mode() == 'i' end, 'could not enter insert mode')
  end
  assert(tests[vim.env.NVIM_COMPLETION_CASE], 'unknown test case')()
  io.stdout:write(vim.env.NVIM_COMPLETION_CASE .. ' passed\n')
  vim.cmd('qa!')
end)
local function step()
  local ok, err = coroutine.resume(task)
  if not ok then
    fail(debug.traceback(task, err))
  elseif coroutine.status(task) ~= 'dead' then
    vim.defer_fn(step, 10)
  end
end
vim.defer_fn(step, 0)
vim.defer_fn(function() fail('completion test timed out') end, 10000)
