// Exercise the real Table render and ColumnSetting setup without a browser or production bundle.
// Element Plus rendering is stubbed; Vue reactivity, table mutations and drawer state are real.
async function main() {
  const assert = require('node:assert/strict')
  const fs = require('node:fs')
  const path = require('node:path')
  const vm = require('node:vm')
  const { createRequire } = require('node:module')
  const r = createRequire(path.resolve(__dirname, '../package.json'))
  const lodash = await import('lodash-es')
  const vue = r('vue')
  const ts = r('typescript')
  const compiler = r('@vue/compiler-sfc')
  const source = fs.readFileSync(
    path.resolve(__dirname, '../src/components/Table/src/Table.vue'),
    'utf8'
  )
  const script = compiler.parse(source).descriptor.script.content
  const compiled = ts.transpileModule(script, {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
      jsx: ts.JsxEmit.React,
      jsxFactory: 'h',
      jsxFragmentFactory: 'Fragment'
    }
  }).outputText
  const chain = () => ({ def: (value) => ({ default: value }), validate: chain })
  const propTypes = { bool: chain(), number: chain(), string: chain(), oneOfType: chain }
  const stub = (name, props = []) =>
    vue.defineComponent({
      name,
      props,
      setup(props, { slots }) {
        return () => vue.h(name, { ...props }, name === 'column' ? [] : slots.default?.())
      }
    })
  const el = {
    ElTable: stub('table', ['data']),
    ElTableColumn: stub('column', ['label', 'prop']),
    ElPagination: stub('pagination'),
    ElImage: stub('image'),
    ElEmpty: stub('empty'),
    ElCard: stub('card')
  }
  // Mount the actual column-settings setup so its deep watcher participates in the test.
  let columnSettings
  const columnSource = fs.readFileSync(
    path.resolve(__dirname, '../src/components/Table/src/components/ColumnSetting.vue'),
    'utf8'
  )
  const columnScript = compiler.compileScript(compiler.parse(columnSource).descriptor, {
    id: 'column-setting-regression'
  }).content
  const columnCode = ts.transpileModule(columnScript, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText
  const columnModule = { exports: {} }
  vm.runInNewContext(columnCode, {
    exports: columnModule.exports,
    module: columnModule,
    require(id) {
      if (id === 'vue') return vue
      if (id === 'lodash-es') return lodash
      if (id === '@/constants') return { DEFAULT_FILTER_COLUMN: ['expand', 'selection'] }
      return {}
    }
  })
  columnModule.exports.default.render = () => null
  const actions = vue.defineComponent({
    props: ['columns'],
    setup(props) {
      return () =>
        vue.h(columnModule.exports.default, {
          columns: props.columns,
          ref(value) {
            columnSettings = value
          }
        })
    }
  })
  const moduleObject = { exports: {} }
  vm.runInNewContext(compiled, {
    exports: moduleObject.exports,
    module: moduleObject,
    h: vue.h,
    Fragment: vue.Fragment,
    require(id) {
      if (id === 'vue') return vue
      if (id === 'element-plus') return el
      if (id === '@/utils/propTypes') return { propTypes }
      if (id === 'lodash-es') return lodash
      if (id === './helper') return { setIndex: (_, index) => index + 1 }
      if (id === '@/utils/tsxHelper') return { getSlot: (slots, name, args) => slots[name]?.(args) }
      if (id === './components/TableActions.vue') return { default: actions }
      return {}
    }
  })
  const host = (type) => ({ type, children: [], props: {}, parent: null })
  const renderer = vue.createRenderer({
    patchProp(el, key, old, val) {
      el.props[key] = val
    },
    insert(el, parent, anchor) {
      if (el.parent) {
        const pos = el.parent.children.indexOf(el)
        if (pos >= 0) el.parent.children.splice(pos, 1)
      }
      const index = anchor ? parent.children.indexOf(anchor) : -1
      parent.children.splice(index < 0 ? parent.children.length : index, 0, el)
      el.parent = parent
    },
    remove(el) {
      if (!el.parent) return
      const index = el.parent.children.indexOf(el)
      if (index >= 0) el.parent.children.splice(index, 1)
      el.parent = null
    },
    createElement: host,
    createText(text) {
      return { ...host('text'), text }
    },
    createComment(text) {
      return { ...host('comment'), text }
    },
    setText(node, text) {
      node.text = text
    },
    setElementText(el, text) {
      el.text = text
      el.children = []
    },
    parentNode(el) {
      return el.parent
    },
    nextSibling(el) {
      return el.parent?.children[el.parent.children.indexOf(el) + 1]
    }
  })
  const walk = (node, kind) => [
    ...(node.type === kind ? [node] : []),
    ...node.children.flatMap((child) => walk(child, kind))
  ]
  const root = host('root')
  const columns = vue.reactive([{ field: 'a', label: 'A' }])
  const props = vue.reactive({
    columns,
    showAction: true,
    showConfirm: true,
    pagination: false,
    data: []
  })
  let exposed
  const app = renderer.createApp({
    setup() {
      return () =>
        vue.h(moduleObject.exports.default, {
          ...props,
          ref: (value) => {
            exposed = value
          }
        })
    }
  })
  app.config.warnHandler = () => {}
  app.mount(root)
  const state = () => ({
    columns: walk(root, 'column').map((node) => node.props.label),
    settings: [columnSettings.$.setupState.settingColumns.map((column) => column.label).join(',')]
  })
  const cases = []
  const check = (name, expected) => {
    const actual = state()
    assert.deepEqual(actual.columns, expected, name + ': main table')
    assert.equal(actual.settings[0], expected.join(','), name + ': column settings')
    cases.push(name)
  }
  check('initial reactive column', ['A'])
  columns[0].label = 'A changed'
  await vue.nextTick()
  check('external reactive nested update', ['A changed'])
  props.columns = [{ field: 'b', label: 'B' }]
  await vue.nextTick()
  check('external reactive prop replacement', ['B'])
  exposed.setProps({ columns: [{ field: 'c', label: 'C' }] })
  await vue.nextTick()
  check('programmatic raw override', ['C'])
  exposed.setColumn([{ field: 'c', path: 'label', value: 'C changed' }])
  await vue.nextTick()
  check('programmatic setColumn after raw override', ['C changed'])
  exposed.addColumn({ field: 'd', label: 'D' })
  await vue.nextTick()
  check('programmatic addColumn after raw override', ['C changed', 'D'])
  exposed.delColumn('c')
  await vue.nextTick()
  check('programmatic delColumn after raw override', ['D'])
  app.unmount()
  console.log(JSON.stringify({ passed: cases.length, cases }, null, 2))
}
main().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
