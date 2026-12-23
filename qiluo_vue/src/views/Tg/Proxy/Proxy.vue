<script setup lang="ts">
import { computed, ref, onMounted, onBeforeUnmount, watch } from 'vue'
import { GetTgProxy, SaveTgProxy, TestDirectTg, TestTgProxy, TestSavedTgProxy } from '@/api/tgproxy'
import type { DirectResult, ProxyTestResult } from '@/api/tgproxy'
import TgPage from '@/views/Tg/components/TgPage.vue'
import { BaseButton } from '@/components/Button'
import {
  ElForm,
  ElFormItem,
  ElInput,
  ElInputNumber,
  ElSwitch,
  ElAlert,
  ElTag,
  ElMessage
} from 'element-plus'

const loading = ref(false)
const saving = ref(false)
const testing = ref(false)
const loadError = ref('')
const busy = computed(() => loading.value || saving.value || testing.value)
let active = true

const directLabels = { account: '个人账号', bot: '机器人' } as const
const directLoading = ref(false)
const directResult = ref<DirectResult | null>(null)
const directError = ref(false)

const checkDirect = async () => {
  if (directLoading.value) return
  directLoading.value = true
  directError.value = false
  try {
    const res = await TestDirectTg()
    if (!active) return
    if (!res?.data?.account || !res.data.bot) throw new Error('未收到直连检测结果')
    directResult.value = res.data
  } catch {
    if (active) directError.value = true
  } finally {
    if (active) directLoading.value = false
  }
}

const form = ref({
  enable: '0',
  proxy_type: 'socks5',
  host: '',
  port: 1080 as number | undefined,
  username: '',
  password: '',
  remark: ''
})

const hasPassword = ref(false)
const hasSavedProxy = ref(false)
const clearPassword = ref(false)
const checkingSaved = ref(false)
const lastCheckAt = ref('')
const lastCheckOk = ref('0')
const lastLatency = ref(0)
const lastError = ref('')
const testResult = ref<ProxyTestResult | null>(null)

watch(form, () => (testResult.value = null), { deep: true, flush: 'sync' })

const load = async (preserveDraft = false) => {
  loading.value = true
  if (!preserveDraft) loadError.value = ''
  try {
    const res = await GetTgProxy()
    if (!active) return
    if (!res?.data) throw new Error('代理配置读取失败，请重试')
    const d = res.data
    hasSavedProxy.value = Boolean(d.host && d.port)
    if (!preserveDraft) {
      clearPassword.value = false
      form.value = {
        enable: d.enable,
        proxy_type: d.proxy_type,
        host: d.host,
        port: d.port || 1080,
        username: d.username,
        password: '',
        remark: d.remark || ''
      }
    }
    hasPassword.value = d.has_password
    lastCheckAt.value = d.last_check_at || ''
    lastCheckOk.value = d.last_check_ok
    lastLatency.value = d.last_latency
    lastError.value = d.last_error || ''
  } catch (e: any) {
    if (!active) return
    const message = e?.response?.data?.message || e?.message || '代理配置读取失败，请重试'
    if (preserveDraft) ElMessage.warning('检测记录刷新失败，当前填写的内容已保留')
    else loadError.value = message
  } finally {
    if (active) loading.value = false
  }
}

const validate = () => {
  if (!form.value.host.trim()) {
    ElMessage.warning('请填写代理地址')
    return false
  }
  if (
    !Number.isInteger(form.value.port) ||
    Number(form.value.port) < 1 ||
    Number(form.value.port) > 65535
  ) {
    ElMessage.warning('端口必须是 1 至 65535 之间的整数')
    return false
  }
  return true
}

/** 草稿测试不写入历史，不使用已保存的认证信息。 */
const handleTest = async () => {
  if (busy.value || loadError.value || !validate()) return
  if (hasPassword.value && !clearPassword.value && form.value.username && !form.value.password) {
    ElMessage.warning('测试草稿请重新输入密码，或点击“测试已保存配置”')
    return
  }
  testing.value = true
  testResult.value = null
  try {
    const res = await TestTgProxy({
      host: form.value.host.trim(),
      port: Number(form.value.port),
      username: form.value.username,
      password: clearPassword.value ? '' : form.value.password
    })
    if (!active) return
    if (!res?.data) throw new Error('未收到代理检测结果')
    testResult.value = res.data
    if (res.data.ok) ElMessage.success(res.data.message)
  } catch (e: any) {
    if (!active) return
    ElMessage.error(e?.response?.data?.message || e?.message || '测试失败')
  } finally {
    if (active) testing.value = false
  }
}

const handleTestSaved = async () => {
  if (busy.value || loadError.value || !hasSavedProxy.value) return
  testing.value = true
  checkingSaved.value = true
  testResult.value = null
  try {
    const res = await TestSavedTgProxy()
    if (!active) return
    if (!res?.data) throw new Error('未收到代理检测结果')
    testResult.value = { ...res.data, message: '已保存配置 · ' + res.data.message }
  } catch (e: any) {
    if (active) ElMessage.error(e?.response?.data?.message || e?.message || '已保存代理测试失败')
  } finally {
    if (active) await load(true)
    checkingSaved.value = false
    testing.value = false
  }
}

const handleSave = async () => {
  if (busy.value || loadError.value || !validate()) return
  saving.value = true
  try {
    await SaveTgProxy({
      enable: form.value.enable,
      proxy_type: form.value.proxy_type,
      host: form.value.host.trim(),
      port: Number(form.value.port),
      username: form.value.username,
      password: clearPassword.value ? '' : form.value.password || undefined,
      remark: form.value.remark
    })
    if (!active) return
    ElMessage.success('保存成功')
    await load()
  } catch (e: any) {
    if (active) ElMessage.error(e?.response?.data?.message || e?.message || '保存失败')
  } finally {
    if (active) saving.value = false
  }
}

onMounted(() => {
  void checkDirect()
  void load()
})
onBeforeUnmount(() => {
  active = false
})
</script>

<template>
  <TgPage
    title="代理设置"
    description="配置 Telegram 连接使用的 SOCKS5 代理，并检查网络连通性。"
    icon="vi-ep:connection"
  >
    <section class="tg-proxy__direct" aria-labelledby="tg-direct-title">
      <h2 id="tg-direct-title">本机直连 Telegram</h2>
      <div class="tg-proxy__checks" role="status" :aria-busy="directLoading">
        <span v-if="directLoading">正在检测服务器直连…</span>
        <span v-else-if="directError" class="tg-proxy__error">检测未完成，请重试</span>
        <template v-else-if="directResult">
          <span v-for="(label, key) in directLabels" :key="key" class="tg-proxy__check">
            {{ label }}
            <ElTag :type="directResult[key].ok ? 'success' : 'danger'" size="small">
              {{ directResult[key].message }}
            </ElTag>
            <span v-if="directResult[key].ok">{{ directResult[key].latency_ms }} ms</span>
          </span>
        </template>
      </div>
      <BaseButton size="small" :loading="directLoading" @click="checkDirect">重新检测</BaseButton>
    </section>

    <ElAlert
      v-if="loadError"
      type="error"
      show-icon
      :closable="false"
      class="mb-16px"
      :title="loadError"
    />
    <BaseButton v-if="loadError" class="mb-16px" :disabled="busy" @click="load()"
      >重新加载</BaseButton
    >

    <div class="tg-proxy__layout">
      <section class="tg-proxy__section" aria-labelledby="tg-proxy-connection">
        <h2 id="tg-proxy-connection" class="tg-proxy__heading">连接配置</h2>
        <p class="tg-proxy__description">保存后，TG 账号登录与消息拉取将按此配置连接。</p>
        <ElForm
          :model="form"
          :disabled="busy || !!loadError"
          label-position="top"
          class="tg-proxy__form"
          v-loading="loading"
        >
          <ElFormItem label="启用代理">
            <ElSwitch v-model="form.enable" active-value="1" inactive-value="0" />
            <span class="tg-proxy__switch-label">{{ form.enable === '1' ? '启用' : '停用' }}</span>
          </ElFormItem>

          <ElFormItem label="代理类型">
            <ElInput v-model="form.proxy_type" disabled />
          </ElFormItem>

          <ElFormItem label="代理地址">
            <ElInput v-model="form.host" placeholder="如 127.0.0.1 或 example.com" />
          </ElFormItem>

          <ElFormItem label="端口">
            <ElInputNumber
              v-model="form.port"
              :min="1"
              :max="65535"
              :precision="0"
              controls-position="right"
              style="width: 100%"
            />
          </ElFormItem>

          <ElFormItem label="用户名">
            <ElInput v-model="form.username" placeholder="选填，无认证可留空" />
          </ElFormItem>

          <ElFormItem label="密码">
            <ElInput
              v-model="form.password"
              type="password"
              show-password
              :disabled="clearPassword"
              :placeholder="hasPassword ? '已保存，留空表示不修改' : '选填'"
            />
          </ElFormItem>

          <div v-if="hasPassword" class="mb-16px text-13px text-gray-500">
            保存时留空保留原密码。更换地址、端口或用户名时，请重新输入或清除密码。
            <div>保存时清除原密码 <ElSwitch v-model="clearPassword" /></div>
          </div>

          <ElFormItem label="备注">
            <ElInput v-model="form.remark" type="textarea" :rows="2" placeholder="选填" />
          </ElFormItem>

          <ElFormItem class="tg-proxy__actions">
            <BaseButton
              type="primary"
              :loading="saving"
              :disabled="busy || !!loadError"
              @click="handleSave"
              >保存</BaseButton
            >
            <BaseButton
              :loading="testing && !checkingSaved"
              :disabled="busy || !!loadError"
              @click="handleTest"
              >测试草稿</BaseButton
            >
            <BaseButton
              :loading="checkingSaved"
              :disabled="busy || !!loadError || !hasSavedProxy"
              @click="handleTestSaved"
              >测试已保存配置</BaseButton
            >
          </ElFormItem>
        </ElForm>
      </section>

      <aside
        class="tg-proxy__section tg-proxy__status"
        aria-labelledby="tg-proxy-status"
        aria-live="polite"
      >
        <h2 id="tg-proxy-status" class="tg-proxy__heading">连通性检测</h2>
        <p class="tg-proxy__description"
          >代理测试通过 Cloudflare 检查出口，不代表 Telegram 一定可用。测试草稿不会保存配置。</p
        >

        <!-- 测试结果 -->
        <div v-if="testResult" class="mb-16px">
          <ElAlert
            :type="testResult.ok ? 'success' : 'error'"
            show-icon
            :closable="false"
            :title="testResult.message"
          >
            <div v-if="testResult.exit_ip" class="text-13px">出口 IP：{{ testResult.exit_ip }}</div>
          </ElAlert>
        </div>

        <!-- 历史检测结果 -->
        <div class="tg-proxy__history">
          <h3 class="tg-proxy__subheading">已保存配置的最近一次检测</h3>
          <p v-if="loading" class="tg-proxy__description">正在读取检测记录…</p>
          <p v-else-if="loadError" class="tg-proxy__description">检测记录读取失败，请重新加载。</p>
          <p v-else-if="!lastCheckAt" class="tg-proxy__description">尚未检测</p>
          <div v-else>
            <div class="tg-proxy__result">
              <ElTag :type="lastCheckOk === '1' ? 'success' : 'danger'" effect="light">
                {{ lastCheckOk === '1' ? '连通正常' : '连接失败' }}
              </ElTag>
              <span v-if="lastCheckOk === '1'">延迟 {{ lastLatency }} ms</span>
            </div>
            <p class="tg-proxy__description">检测时间：{{ lastCheckAt }}</p>
            <p v-if="lastError" class="tg-proxy__error">错误：{{ lastError }}</p>
          </div>
        </div>
      </aside>
    </div>
  </TgPage>
</template>

<style scoped lang="less">
.tg-proxy__direct {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px 20px;
  padding: 12px 16px;
  margin-bottom: 16px;
  background: var(--el-fill-color-light);
  border-radius: 8px;
  color: var(--el-text-color-regular);
  font-size: 13px;

  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--el-text-color-primary);
  }
}

.tg-proxy__checks {
  flex: 1 1 auto;
  display: flex;
  flex-wrap: wrap;
  gap: 8px 20px;
  font-variant-numeric: tabular-nums;

  .tg-proxy__error {
    margin: 0;
  }
}

.tg-proxy__check {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.tg-proxy__layout {
  display: grid;
  grid-template-columns: minmax(0, 1.4fr) minmax(260px, 1fr);
  align-items: start;
  gap: 20px;
}

.tg-proxy__section {
  min-width: 0;
  padding: 24px;
  border: 1px solid var(--el-border-color-lighter);
  border-radius: 12px;
}

.tg-proxy__heading {
  margin: 0 0 8px;
  font-size: 16px;
  font-weight: 600;
  color: var(--el-text-color-primary);
}

.tg-proxy__description {
  margin: 0 0 20px;
  color: var(--el-text-color-secondary);
  font-size: 13px;
  line-height: 1.7;
  overflow-wrap: anywhere;
}

.tg-proxy__form {
  max-width: 640px;
}

.tg-proxy__switch-label {
  margin-left: 10px;
  color: var(--el-text-color-regular);
}

.tg-proxy__actions {
  margin-bottom: 0;

  :deep(.el-form-item__content) {
    gap: 10px;
  }

  :deep(.el-button + .el-button) {
    margin-left: 0;
  }
}

.tg-proxy__status {
  background: var(--el-fill-color-lighter);
}

.tg-proxy__subheading {
  margin: 0 0 12px;
  font-size: 14px;
  font-weight: 600;
}

.tg-proxy__result {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  margin-bottom: 12px;
  font-size: 13px;
}

.tg-proxy__error {
  margin: 8px 0 0;
  color: var(--el-color-danger);
  font-size: 13px;
  line-height: 1.7;
  overflow-wrap: anywhere;
}

@media (max-width: 900px) {
  .tg-proxy__layout {
    grid-template-columns: minmax(0, 1fr);
  }
}

@media (max-width: 680px) {
  .tg-proxy__direct {
    justify-content: space-between;
  }
  .tg-proxy__checks {
    order: 1;
    flex-basis: 100%;
  }
}

@media (max-width: 600px) {
  .tg-proxy__section {
    padding: 16px;
  }
}
</style>
