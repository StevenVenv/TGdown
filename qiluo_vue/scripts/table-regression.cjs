const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const vue = require('vue')
const ts = require('typescript')
const filename = path.resolve(__dirname, '../src/hooks/web/useTable.ts')
const compiled = ts.transpileModule(fs.readFileSync(filename, 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
}).outputText
const deferred = () => {
  let resolve, reject
  const promise = new Promise((yes, no) => {
    resolve = yes
    reject = no
  })
  return { promise, resolve, reject }
}
const flush = async () => {
  await vue.nextTick()
  await vue.nextTick()
}
const create = (fetchDataApi, overrides = {}) => {
  const messages = []
  const unmounts = []
  const module = { exports: {} }
  vm.runInNewContext(
    compiled,
    {
      module,
      exports: module.exports,
      console,
      require(id) {
        if (id === 'vue')
          return {
            ...vue,
            onMounted() {},
            onBeforeUnmount(fn) {
              unmounts.push(fn)
            }
          }
        if (id === '@/hooks/web/useI18n') return { useI18n: () => ({ t: (key) => key }) }
        if (id === '@/utils/requestError')
          return {
            getRequestErrorMessage: (err, message) =>
              err?.response?.data?.message || err?.message || message
          }
        if (id === 'element-plus')
          return {
            ElMessage: {
              success: (value) => messages.push(['success', value]),
              error: (value) => messages.push(['error', value])
            },
            ElMessageBox: { confirm: overrides.confirm || (async () => {}) }
          }
        if (id === '@/components/Table') return {}
        throw new Error('Unexpected dependency: ' + id)
      }
    },
    { filename }
  )
  const scope = vue.effectScope()
  const state = scope.run(() =>
    module.exports.useTable({ immediate: false, fetchDataApi, fetchDelApi: overrides.fetchDelApi })
  )
  return {
    ...state,
    messages,
    unmount() {
      unmounts.forEach((fn) => fn())
      scope.stop()
    }
  }
}
const cases = []
const test = async (name, run) => {
  await run()
  cases.push(name)
}
;(async () => {
  await test('older requests cannot clear the current loading state or replace results', async () => {
    const old = deferred(),
      current = deferred()
    let calls = 0
    const h = create(() => (++calls === 1 ? old.promise : current.promise))
    const first = h.tableMethods.getList(),
      second = h.tableMethods.getList()
    old.resolve({ list: ['old'], total: 1 })
    await first
    assert.equal(h.tableState.loading.value, true)
    current.resolve({ list: ['current'], total: 1 })
    await second
    assert.equal(h.tableState.dataList.value.join(','), 'current')
    assert.equal(h.tableState.loading.value, false)
    h.unmount()
  })
  await test('failures keep previous records and retry clears the inline error', async () => {
    let fail = false
    const h = create(async () => {
      if (fail) throw { response: { data: { message: '服务暂不可用' } } }
      return { list: ['saved'], total: 1 }
    })
    await h.tableMethods.getList()
    fail = true
    await h.tableMethods.getList()
    assert.equal(h.tableState.loadError.value, '服务暂不可用')
    assert.equal(h.tableState.dataList.value.join(','), 'saved')
    fail = false
    await h.tableMethods.getList()
    assert.equal(h.tableState.loadError.value, '')
    h.unmount()
  })
  await test('page-size changes reset the page and request exactly once', async () => {
    const calls = []
    let h
    h = create(async () => {
      calls.push([h.tableState.page_num.value, h.tableState.page_size.value])
      return { list: [], total: 0 }
    })
    h.tableState.page_num.value = 3
    await flush()
    calls.length = 0
    h.tableState.page_size.value = 20
    await flush()
    assert.deepEqual(calls, [[1, 20]])
    h.unmount()
  })
  await test('late rejected responses cannot replace the current successful state', async () => {
    const old = deferred()
    let count = 0
    const h = create(() =>
      ++count === 1 ? old.promise : Promise.resolve({ list: ['new'], total: 1 })
    )
    const first = h.tableMethods.getList()
    await h.tableMethods.getList()
    old.reject(new Error('stale failure'))
    await first
    assert.equal(h.tableState.loadError.value, '')
    assert.equal(h.tableState.dataList.value.join(','), 'new')
    h.unmount()
  })
  await test('unmount ignores outstanding data and prevents later requests', async () => {
    const pending = deferred()
    let calls = 0
    const h = create(() => {
      calls++
      return pending.promise
    })
    const request = h.tableMethods.getList()
    h.unmount()
    pending.resolve({ list: ['late'], total: 1 })
    await request
    await h.tableMethods.getList()
    assert.equal(h.tableState.dataList.value.length, 0)
    assert.equal(calls, 1)
  })
  await test('duplicate confirmation is locked and leaving the page prevents deletion', async () => {
    const confirmation = deferred()
    let confirms = 0,
      deletes = 0
    const h = create(async () => ({ list: [], total: 0 }), {
      confirm: () => {
        confirms++
        return confirmation.promise
      },
      fetchDelApi: async () => {
        deletes++
        return true
      }
    })
    const pending = h.tableMethods.delList(1)
    await h.tableMethods.delList(1)
    assert.equal(confirms, 1)
    h.unmount()
    confirmation.resolve()
    await pending
    assert.equal(deletes, 0)
    assert.equal(h.messages.length, 0)
  })
  await test('deletion errors are reported and cancellation leaves the API untouched', async () => {
    const h = create(async () => ({ list: [], total: 0 }), {
      fetchDelApi: async () => {
        throw new Error('模拟删除失败')
      }
    })
    await h.tableMethods.delList(1)
    assert.equal(h.messages[0][0], 'error')
    assert.equal(h.messages[0][1], '模拟删除失败')
    h.unmount()
    let deletes = 0
    const cancelled = create(async () => ({ list: [], total: 0 }), {
      confirm: async () => {
        throw 'cancel'
      },
      fetchDelApi: async () => {
        deletes++
        return true
      }
    })
    await cancelled.tableMethods.delList(1)
    assert.equal(deletes, 0)
    assert.equal(cancelled.messages.length, 0)
    cancelled.unmount()
  })
  await test('deleting the last page returns to the new final page with one refresh', async () => {
    let reads = 0
    const h = create(
      async () => {
        reads++
        return { list: [], total: 20 }
      },
      { fetchDelApi: async () => true }
    )
    h.tableState.page_num.value = 3
    await flush()
    h.tableState.total.value = 23
    reads = 0
    await h.tableMethods.delList(3)
    await flush()
    assert.equal(h.tableState.page_num.value, 2)
    assert.equal(reads, 1)
    h.unmount()
  })
  console.log(JSON.stringify({ passed: cases.length, cases }, null, 2))
})().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
