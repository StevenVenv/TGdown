const fs = require('node:fs')
const vm = require('node:vm')
const assert = require('node:assert/strict')
const projectRequire = require('node:module').createRequire(
  require('node:path').resolve(__dirname, '../package.json')
)
const vue = projectRequire('vue')
const { parse, compileScript } = projectRequire('@vue/compiler-sfc')
const { transformSync } = projectRequire('esbuild')
const source = fs.readFileSync(
  require('node:path').resolve(
    __dirname,
    '../src/views/Tg/DownloadTemplates/DownloadTemplates.vue'
  ),
  'utf8'
)
const code = transformSync(compileScript(parse(source).descriptor, { id: 'audit' }).content, {
  loader: 'ts',
  format: 'cjs'
}).code
const callbacks = [],
  calls = { groups: [], saves: [], libraries: [] }
const defer = () => {
  let resolve
  const promise = new Promise((r) => (resolve = r))
  return { promise, resolve }
}
let saveDeferred, libraryDeferred
const list = async () => ({ data: { list: [] } })
const api = {
  GetTgAccountList: list,
  GetTgDownloadTemplates: list,
  GetTgKeywordLibraries: list,
  GetTgGroups: (args) => {
    const d = defer()
    calls.groups.push({ args, ...d })
    return d.promise
  },
  SaveTgDownloadTemplate: (args) => {
    calls.saves.push(JSON.parse(JSON.stringify(args)))
    return saveDeferred?.promise || Promise.resolve({ data: { id: 'saved' } })
  },
  SaveTgKeywordLibrary: (args) => {
    calls.libraries.push(JSON.parse(JSON.stringify(args)))
    return libraryDeferred?.promise || Promise.resolve({ data: { id: 'library' } })
  }
}
const noop = () => {}
const sandbox = {
  module: { exports: {} },
  require(name) {
    if (name === 'vue')
      return { ...vue, onMounted: noop, onBeforeUnmount: (fn) => callbacks.push(fn) }
    if (name === 'vue-router') return { useRouter: () => ({ push: noop }) }
    if (name === 'element-plus')
      return new Proxy(
        { ElMessage: new Proxy({}, { get: () => noop }) },
        { get: (t, k) => t[k] || noop }
      )
    if (name.startsWith('@/api/')) return api
    return {}
  }
}
sandbox.exports = sandbox.module.exports
vm.runInNewContext(code, sandbox)
const s = sandbox.module.exports.default.setup({}, { expose: noop })
const flush = async () => {
  await vue.nextTick()
  await Promise.resolve()
  await Promise.resolve()
}
const template = () => ({
  id: 't',
  name: 'Template',
  remark: '',
  initial_limit: 50,
  order: 'desc',
  media_types: ['image'],
  caption_keywords: ['keep'],
  rules: {
    ...s.defaultRules(),
    group_mode: 'album',
    exclude_keywords: ['original'],
    caption_replacements: [{ from: 'one', to: 'two' }],
    preview_account_id: 'A',
    preview_target_chat_id: 'saved-chat',
    preview_target_chat_type: 'channel'
  }
})
const passed = []
;(async () => {
  assert(!s.mediaOptions.some((x) => x.value === 'message'))
  const original = template()
  s.openEdit(original)
  await flush()
  s.rules.value.exclude_keywords.push('draft')
  s.rules.value.caption_replacements[0].to = 'changed'
  assert.equal(original.rules.exclude_keywords.join(','), 'original')
  assert.equal(original.rules.caption_replacements[0].to, 'two')
  assert.equal(s.rules.value.group_mode, 'album')
  passed.push('media support and isolated template edits')
  const a = calls.groups.at(-1)
  s.rules.value.preview_account_id = 'B'
  s.handlePreviewAccountChange()
  await flush()
  const b = calls.groups.at(-1)
  assert.equal(b.args.id, 'B')
  assert.equal(s.rules.value.preview_target_chat_id, null)
  b.resolve({ data: [{ peer_id: 'b', chat_type: 'channel', title: 'B' }] })
  await flush()
  a.resolve({ data: [{ peer_id: 'a', chat_type: 'channel', title: 'A' }] })
  await flush()
  assert.equal(s.previewGroups.value[0].peer_id, 'b')
  assert.equal(s.previewGroupsLoading.value, false)
  passed.push('account B remains selected after account A response finishes last')
  s.dialogVisible.value = false
  s.openEdit(original)
  await flush()
  calls.groups.at(-1).resolve({ data: [] })
  await flush()
  assert.equal(s.rules.value.preview_target_chat_id, 'saved-chat')
  assert.equal(s.rules.value.exclude_keywords.join(','), 'original')
  passed.push('cancel and reopen restore data, missing group retains saved target')
  s.keywordDraft.value = 'composing'
  s.handleKeywordKeydown({
    key: 'Enter',
    isComposing: true,
    preventDefault() {
      throw Error('IME prevented')
    }
  })
  assert.equal(s.keywordDraft.value, 'composing')
  s.keywordDraft.value = ' caption draft '
  s.excludeKeywordDraft.value = ' excluded draft '
  saveDeferred = defer()
  const saving = s.saveTemplate()
  const payload = calls.saves.at(-1)
  assert.deepEqual(payload.caption_keywords, ['keep', 'caption draft'])
  assert.deepEqual(payload.rules.exclude_keywords, ['original', 'excluded draft'])
  s.dialogVisible.value = false
  s.openCreate()
  await flush()
  saveDeferred.resolve({ data: { id: 'saved' } })
  await saving
  assert.equal(s.dialogVisible.value, true)
  passed.push('draft keywords saved, IME ignored, previous save leaves reopened editor open')
  s.openLibraryDialog()
  s.libraryForm.name = 'Library'
  s.libraryKeywordDraft.value = ' pending keyword '
  libraryDeferred = defer()
  const savingLibrary = s.saveLibrary()
  assert.deepEqual(calls.libraries.at(-1).keywords, ['pending keyword'])
  s.libraryDialogVisible.value = false
  s.openLibraryDialog()
  libraryDeferred.resolve({ data: { id: 'old-library' } })
  await savingLibrary
  assert.equal(s.libraryDialogVisible.value, true)
  assert.notEqual(s.rules.value.keyword_library_id, 'old-library')
  passed.push('library keyword draft saved and stale library save leaves new editor unchanged')
  const initialLoad = api.GetTgDownloadTemplates
  api.GetTgDownloadTemplates = async () => {
    throw new Error('模板读取失败')
  }
  s.templates.value = [original]
  await s.loadTemplates()
  assert.equal(s.loadError.value, '模板读取失败')
  assert.equal(s.templates.value[0].id, original.id)
  api.GetTgDownloadTemplates = initialLoad
  await s.loadTemplates()
  assert.equal(s.loadError.value, '')
  passed.push('template load failure retains saved rows and retry clears the error')
  const oldList = defer(),
    latestList = defer()
  let listRequests = 0
  api.GetTgDownloadTemplates = () => (++listRequests === 1 ? oldList.promise : latestList.promise)
  const older = s.loadTemplates(),
    latest = s.loadTemplates()
  latestList.resolve({ data: { list: [{ ...original, name: 'current' }] } })
  await latest
  oldList.resolve({ data: { list: [{ ...original, name: 'old' }] } })
  await older
  assert.equal(s.templates.value[0].name, 'current')
  api.GetTgDownloadTemplates = initialLoad
  passed.push('template lists ignore older responses')
  s.rules.value.preview_enabled = true
  s.rules.value.cleanup_local_files = true
  s.applyPreset('forward')
  await flush()
  assert.equal(s.rules.value.preview_enabled, false)
  assert.equal(s.rules.value.cleanup_local_files, false)
  assert.equal(s.rules.value.upload_mode, 'account')
  s.rules.value.preview_enabled = true
  s.applyPreset('download')
  await flush()
  assert.equal(s.rules.value.preview_enabled, false)
  passed.push('forward and local-only presets disable incompatible previews and cleanup')
  s.rules.value.preview_account_id = 'Z'
  await flush()
  const z = calls.groups.at(-1)
  callbacks.forEach((fn) => fn())
  z.resolve({ data: [{ peer_id: 'stale', chat_type: 'channel' }] })
  await flush()
  assert(!s.previewGroups.value.some((x) => x.peer_id === 'stale'))
  passed.push('unmount invalidates pending preview response')
  console.log(JSON.stringify({ passed: passed.length, cases: passed }, null, 2))
})().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
