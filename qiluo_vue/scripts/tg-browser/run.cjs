// Optional Playwright regression suite. Run from qiluo_vue with node scripts/tg-browser/run.cjs.
const assert = require('node:assert/strict')
const path = require('node:path')
const { chromium } = require('playwright-core')

const report = { tests: [], pageErrors: [], unexpectedApi: [] }
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const ok = (data) => ({ code: 200, message: 'ok', data })
const accounts = ['A', 'B'].map((id, index) => ({
  id,
  account_type: 'tg',
  name: '账号' + id,
  status: '0',
  phone: '',
  api_id: 0,
  api_hash: '',
  bot_token: '',
  session_path: '',
  remark: ''
}))
const group = (id) => ({
  peer_id: id,
  chat_type: 'channel',
  title: '群组' + id,
  username: '',
  joined: true
})
const proxy = {
  id: '1',
  enable: '1',
  proxy_type: 'socks5',
  host: 'saved.example',
  port: 1080,
  username: 'saved-user',
  has_password: true,
  remark: 'saved remark',
  last_check_ok: '0',
  last_latency: 0
}
const appConfig = {
  id: '1',
  configured: true,
  app_id: 2040,
  effective_app_id: 2040,
  using_fallback: false,
  app_hash: '****masked',
  remark: 'saved app'
}
async function run(origin) {
  const browser = await chromium.launch({
    executablePath: process.env.TG_BROWSER_EXECUTABLE,
    headless: true
  })
  async function test(name, body) {
    const page = await browser.newPage({
      viewport: { width: 1440, height: 1100 },
      serviceWorkers: 'block'
    })
    page.setDefaultTimeout(12000)
    page.on('pageerror', (error) => report.pageErrors.push({ test: name, error: error.message }))
    let handler
    const calls = []
    await page.route('**/*', (route) => {
      const u = new URL(route.request().url())
      if (
        u.origin === origin &&
        route.request().method() === 'GET' &&
        !u.pathname.startsWith('/api/')
      )
        return route.continue()
      return route.abort()
    })
    await page.route(origin + '/api/**', async (route) => {
      const request = route.request()
      const url = new URL(request.url())
      calls.push({ path: url.pathname, method: request.method() })
      const result = await handler?.(url, request)
      if (result) {
        if (result.abort) return route.abort(result.abort)
        if (result.delay) await delay(result.delay)
        return route.fulfill({ status: result.status || 200, json: result.json || ok(result.data) })
      }
      const p = url.pathname
      let data
      if (p === '/api/tg/account/list') data = { list: accounts, total: accounts.length }
      else if (p.endsWith('/keyword-libraries') || p.endsWith('/templates') || p.endsWith('/tasks'))
        data = { list: [] }
      else if (p.endsWith('/avatar') || p.endsWith('/chat_avatar')) data = null
      else if (p.endsWith('/profile')) data = { avatar_data_url: null }
      else {
        report.unexpectedApi.push({ test: name, path: p })
        return route.fulfill({ status: 500, json: { message: 'Unexpected mock request' } })
      }
      return route.fulfill({ json: ok(data) })
    })
    const open = async (component, responder) => {
      handler = responder
      await page.goto(origin + '/scripts/tg-browser/index.html?component=' + component, {
        waitUntil: 'domcontentloaded',
        timeout: 120000
      })
      await page.waitForFunction(() => window.auditReady, {}, { timeout: 120000 })
    }
    try {
      await body({ page, open, calls })
      report.tests.push({ name, passed: true })
      console.log('PASS ' + name)
    } catch (error) {
      report.tests.push({ name, passed: false, error: error.message })
      console.log('FAIL ' + name + ' ' + error.message)
    } finally {
      await page.close()
    }
  }
  try {
    await test('proxy preserves draft on success and failure and preserves saved remark', async ({
      page,
      open
    }) => {
      let mode = 'success'
      let saved
      await open('proxy', async (url, request) => {
        if (url.pathname.endsWith('/proxy/get')) return { data: proxy }
        if (url.pathname.endsWith('/proxy/test'))
          return mode === 'success'
            ? { data: { ok: true, message: '模拟检测成功', latency_ms: 5 } }
            : { status: 500, json: { message: '模拟连接失败' } }
        if (url.pathname.endsWith('/proxy/save')) {
          saved = request.postDataJSON()
          return { data: 'saved' }
        }
      })
      const host = page.getByPlaceholder('如 127.0.0.1 或 example.com')
      await host.waitFor()
      await page.waitForFunction(
        () =>
          document.querySelector('input[placeholder="如 127.0.0.1 或 example.com"]').value ===
          'saved.example'
      )
      await host.fill('draft.example')
      const secret = page.locator('input[type="password"]')
      await secret.fill('mock-draft')
      const remark = page.locator('textarea')
      for (const result of ['模拟检测成功', '模拟连接失败']) {
        await page.getByRole('button', { name: '测试草稿', exact: true }).click()
        await page.getByText(result, { exact: true }).first().waitFor()
        await page.waitForFunction(
          () => !document.querySelector('input[placeholder="如 127.0.0.1 或 example.com"]').disabled
        )
        assert.equal(await host.inputValue(), 'draft.example')
        assert.equal(await secret.inputValue(), 'mock-draft')
        assert.equal(await remark.inputValue(), 'saved remark')
        mode = 'failure'
      }
      await page.getByRole('button', { name: '保存', exact: true }).click()
      await page.waitForFunction(
        () =>
          document.querySelector('input[placeholder="如 127.0.0.1 或 example.com"]').value ===
          'saved.example'
      )
      assert.equal(saved.remark, 'saved remark')
      assert.equal(saved.host, 'draft.example')
    })
    await test('saved proxy check retains the unsaved draft and sends no draft body', async ({
      page,
      open,
      calls
    }) => {
      let body = 'unset'
      await open('proxy', async (url, request) => {
        if (url.pathname.endsWith('/proxy/get')) return { data: proxy }
        if (url.pathname.endsWith('/proxy/test_saved')) {
          body = request.postData()
          return { data: { ok: true, message: '模拟已保存代理成功', latency_ms: 5 } }
        }
      })
      const host = page.getByPlaceholder('如 127.0.0.1 或 example.com')
      await page.waitForFunction(
        () =>
          document.querySelector('input[placeholder="如 127.0.0.1 或 example.com"]')?.value ===
          'saved.example'
      )
      await host.fill('draft.example')
      await page.getByRole('button', { name: '测试已保存配置', exact: true }).click()
      await page
        .getByText(/已保存配置 · 模拟已保存代理成功/)
        .first()
        .waitFor()
      assert.equal(await host.inputValue(), 'draft.example')
      assert.ok(!body || body === '{}')
      assert.equal(calls.filter((c) => c.path.endsWith('/proxy/test_saved')).length, 1)
    })
    await test('preview receipts and cancel resume', async ({ page, open, calls }) => {
      const task = {
        task_id: '76',
        account_id: 'A',
        peer_id: '-123',
        monitor: true,
        order: 'desc',
        limit: 30,
        downloaded_count: 1,
        target_count: 1,
        status: 'paused',
        rules: { publish_mode: 'none', preview_enabled: true }
      }
      const rec = {
        message_id: 22,
        file_name: 'sample.mp4',
        media_type: 'video',
        status: 'downloaded',
        preview_root_message_id: 502,
        preview_frames_sent: 10,
        preview_published: false
      }
      await open('download', async (url) => {
        if (url.pathname.endsWith('/tasks')) return { data: { list: [task] } }
        if (url.pathname.endsWith('/tasks/detail')) return { data: { task, records: [rec] } }
      })
      await page.getByRole('button', { name: '继续', exact: true }).click()
      await page.getByText('确认继续发布任务', { exact: true }).waitFor()
      await page.getByRole('button', { name: '取消', exact: true }).click()
      await page.getByRole('button', { name: '下载记录', exact: true }).click()
      await page
        .getByText(/未完成.*502.*已发 10 帧/)
        .first()
        .waitFor()
      assert.equal(calls.filter((c) => c.path.endsWith('/tasks/resume')).length, 0)
    })
    await test('pause in progress disables the action and sends no control request', async ({
      page,
      open,
      calls
    }) => {
      const task = {
        task_id: '77',
        account_id: 'A',
        peer_id: '-123',
        monitor: true,
        order: 'asc',
        limit: 5,
        downloaded_count: 0,
        target_count: 1,
        status: 'pausing',
        rules: { publish_mode: 'none' }
      }
      await open('download', async (url) =>
        url.pathname.endsWith('/tasks') ? { data: { list: [task] } } : undefined
      )
      const button = page.getByRole('button', { name: '暂停中', exact: true })
      await button.waitFor()
      assert.equal(await button.isDisabled(), true)
      assert.equal(
        calls.some((c) => c.path.endsWith('/pause') || c.path.endsWith('/resume')),
        false
      )
    })
    await test('cover receipts distinguish confirmed images, legacy rows and unselected attachments', async ({
      page,
      open
    }) => {
      const task = {
        task_id: '78',
        account_id: 'A',
        peer_id: '-123',
        monitor: false,
        order: 'asc',
        limit: 5,
        downloaded_count: 3,
        target_count: 3,
        status: 'completed',
        rules: { publish_mode: 'cover_reply' }
      }
      const file = {
        file_name: 'a.jpg',
        media_type: 'image',
        status: 'downloaded',
        cover_published: true,
        published_message_ids: [501]
      }
      const records = [
        { ...file, message_id: 1, cover_image_confirmed: true },
        { ...file, message_id: 2, file_name: 'b.jpg' },
        {
          ...file,
          message_id: 3,
          file_name: 'c.bin',
          media_type: 'file',
          published_message_ids: []
        }
      ]
      await open('download', async (url) => {
        if (url.pathname.endsWith('/tasks')) return { data: { list: [task] } }
        if (url.pathname.endsWith('/tasks/detail')) return { data: { task, records } }
      })
      await page.getByRole('button', { name: '下载记录', exact: true }).click()
      for (const [name, receipt] of [
        ['a.jpg', '501'],
        ['b.jpg', '历史封面，待核对'],
        ['c.bin', '未单独发布']
      ]) {
        const row = page.getByRole('row').filter({ hasText: name })
        await row.getByText(receipt, { exact: true }).first().waitFor()
      }
    })
    await test('proxy load failure prevents accidental save', async ({ page, open, calls }) => {
      await open('proxy', async (url) =>
        url.pathname.endsWith('/proxy/get')
          ? { status: 500, json: { message: '模拟读取失败' } }
          : undefined
      )
      await page.getByRole('button', { name: '重新加载', exact: true }).waitFor()
      assert.equal(await page.getByRole('button', { name: '保存', exact: true }).isDisabled(), true)
      assert.equal(await page.getByPlaceholder('如 127.0.0.1 或 example.com').isDisabled(), true)
      assert.equal(
        calls.some((c) => c.path.endsWith('/proxy/save')),
        false
      )
    })
    await test('app reset clears secret and save rejects cleared API ID', async ({
      page,
      open,
      calls
    }) => {
      await open('app', async (url) =>
        url.pathname.endsWith('/app_config/get') ? { data: appConfig } : undefined
      )
      const secret = page.locator('input[type="password"]')
      await secret.waitFor()
      await page.waitForFunction(() => !document.querySelector('input[type="password"]').disabled)
      await secret.fill('0123456789abcdef0123456789abcdef')
      await page.getByRole('button', { name: '重置', exact: true }).click()
      await page.waitForFunction(
        () => document.querySelector('input[type="password"]').value === ''
      )
      const id = page.getByRole('spinbutton')
      await id.fill('')
      await id.blur()
      await page.getByRole('button', { name: '保存', exact: true }).click()
      await page.getByText('API ID 必须是 1 至 2147483647 之间的整数', { exact: true }).waitFor()
      assert.equal(
        calls.some((c) => c.path.endsWith('/app_config/save')),
        false
      )
    })
    await test('QR initial failure stops polling and reopening defaults to phone', async ({
      page,
      open,
      calls
    }) => {
      await open('login', async (url) =>
        url.pathname.endsWith('/login/do')
          ? { status: 503, json: { message: '模拟二维码网络失败' } }
          : undefined
      )
      await page.evaluate(() => {
        void window.auditOpen('A', '账号A')
      })
      await page.getByRole('tab', { name: '扫码登录', exact: true }).click()
      await page.getByRole('button', { name: '生成二维码', exact: true }).click()
      await page.getByText('模拟二维码网络失败', { exact: true }).first().waitFor()
      const before = calls.filter((c) => c.path.endsWith('/login/do')).length
      await delay(3500)
      assert.equal(calls.filter((c) => c.path.endsWith('/login/do')).length, before)
      await page.evaluate(() => {
        void window.auditOpen('B', '账号B')
      })
      await page.getByPlaceholder('国际格式，如 +8613800138000').waitFor()
      assert.equal(
        await page
          .getByRole('tab', { name: '手机号登录', exact: true })
          .getAttribute('aria-selected'),
        'true'
      )
    })
    await test('phone challenge survives network failure and resets on expiry', async ({
      page,
      open
    }) => {
      let codes = 0
      await open('login', async (url, request) => {
        if (!url.pathname.endsWith('/login/do')) return
        const body = request.postDataJSON()
        if (!body.code) return { data: { step: 'need_code', message: '已发送模拟验证码' } }
        codes++
        return codes === 1
          ? { abort: 'failed' }
          : { status: 400, json: { message: '验证码错误或已过期，请重新获取验证码' } }
      })
      await page.evaluate(() => {
        void window.auditOpen('A', '账号A')
      })
      const phone = page.getByPlaceholder('国际格式，如 +8613800138000')
      await phone.fill('+8613800138000')
      await page.getByRole('button', { name: '发送验证码', exact: true }).click()
      const code = page.getByPlaceholder('请输入 5 位验证码')
      await code.waitFor()
      assert.equal(await phone.isDisabled(), true)
      await code.fill('12345')
      await page.getByRole('button', { name: '提交验证码', exact: true }).click()
      await page.waitForFunction(
        () =>
          document.querySelector('input[placeholder="请输入 5 位验证码"]') &&
          !document.querySelector('input[placeholder="请输入 5 位验证码"]').disabled
      )
      assert.equal(await code.inputValue(), '12345')
      await page.getByRole('button', { name: '提交验证码', exact: true }).click()
      await page.getByRole('button', { name: '发送验证码', exact: true }).waitFor()
      assert.equal(await phone.isDisabled(), false)
    })
    await test('groups ignore old account response without clearing current loading', async ({
      page,
      open
    }) => {
      await open('groups', async (url) =>
        url.pathname.endsWith('/login/groups')
          ? {
              delay: url.searchParams.get('id') === 'A' ? 150 : 650,
              data: [group(url.searchParams.get('id'))]
            }
          : undefined
      )
      await page.evaluate(() => {
        void window.auditOpen('A', '账号A')
      })
      await delay(40)
      await page.evaluate(() => {
        void window.auditOpen('B', '账号B')
      })
      await delay(250)
      await page.getByText('加载中...', { exact: true }).waitFor()
      assert.equal(await page.getByText('群组A', { exact: true }).count(), 0)
      await page.getByText('群组B', { exact: true }).waitFor()
    })
    await test('bot chat list ignores previous bot response', async ({ page, open }) => {
      await open('bots', async (url) =>
        url.pathname.endsWith('/bot_chat/list')
          ? {
              delay: url.searchParams.get('bot_id') === 'A' ? 650 : 80,
              data: {
                list: [
                  {
                    id: url.searchParams.get('bot_id'),
                    bot_id: url.searchParams.get('bot_id'),
                    chat_id: '-1001',
                    chat_type: 'channel',
                    title: '机器人会话' + url.searchParams.get('bot_id'),
                    username: '',
                    is_admin: '1',
                    admin_rights: '',
                    member_count: 1
                  }
                ],
                total: 1
              }
            }
          : undefined
      )
      await page.evaluate(() => window.auditOpen('A', '机器人A'))
      await delay(40)
      await page.evaluate(() => window.auditOpen('B', '机器人B'))
      await page.getByText('机器人会话B', { exact: true }).waitFor()
      await delay(800)
      assert.equal(await page.getByText('机器人会话A', { exact: true }).count(), 0)
      assert.equal(await page.getByText('机器人会话B', { exact: true }).count(), 1)
    })
    await test('account delete failure displays error and keeps row', async ({ page, open }) => {
      await open('accounts', async (url) =>
        url.pathname.endsWith('/account/del')
          ? { status: 500, json: { message: '模拟删除失败' } }
          : undefined
      )
      const row = page.getByRole('row').filter({ hasText: '账号A' })
      await row.waitFor()
      await row.getByRole('button', { name: '删除', exact: true }).click()
      await page.getByRole('button', { name: '确定', exact: true }).click()
      await page.getByText('模拟删除失败', { exact: true }).first().waitFor()
      assert.equal(await row.count(), 1)
      assert.equal(await page.getByText('已取消', { exact: true }).count(), 0)
    })
  } finally {
    await browser.close()
  }
  if (
    report.tests.some((t) => !t.passed) ||
    report.pageErrors.length ||
    report.unexpectedApi.length
  ) {
    console.error(report.pageErrors, report.unexpectedApi)
    process.exitCode = 1
  } else console.log('TG browser tests passed:', report.tests.length)
}

async function main() {
  process.chdir(path.resolve(__dirname, '../..'))
  Object.assign(process.env, {
    VITE_API_BASE_PATH: '/api',
    VITE_BASE_PATH: '/',
    VITE_TG_BROWSER_TEST: 'true',
    VITE_USE_MOCK: 'false',
    VITE_USE_ONLINE_ICON: 'false'
  })
  const { createServer, loadConfigFromFile } = await import('vite')
  const { config } = await loadConfigFromFile({ command: 'serve', mode: 'development' })
  // Leave the system clipboard and normal application's API proxy untouched.
  const plugins = config.plugins.filter((plugin) => plugin?.name !== 'server-url-copy')
  const server = await createServer({
    ...config,
    configFile: false,
    logLevel: 'error',
    server: { host: '127.0.0.1', port: 0, hmr: false, open: false },
    plugins
  })
  try {
    await server.listen()
    await run('http://127.0.0.1:' + server.httpServer.address().port)
  } finally {
    await server.close()
  }
}
main().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
