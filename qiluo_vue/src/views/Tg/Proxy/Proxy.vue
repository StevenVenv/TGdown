<script setup lang="ts">
import { computed, ref, onMounted, onBeforeUnmount, watch } from 'vue'
import { GetTgProxy, SaveTgProxy, TestTgProxy, TestSavedTgProxy } from '@/api/tgproxy'
import type { ProxyTestResult } from '@/api/tgproxy'
import { ContentWrap } from '@/components/ContentWrap'
import { BaseButton } from '@/components/Button'
import {
  ElForm,
  ElFormItem,
  ElInput,
  ElInputNumber,
  ElSwitch,
  ElAlert,
  ElMessage
} from 'element-plus'

const loading = ref(false)
const saving = ref(false)
const testing = ref(false)
const loadError = ref('')
const busy = computed(() => loading.value || saving.value || testing.value)
let active = true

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

onMounted(() => load())
onBeforeUnmount(() => {
  active = false
})
</script>

<template>
  <ContentWrap>
    <ElAlert
      type="info"
      show-icon
      :closable="false"
      class="mb-16px"
      title="配置 SOCKS5 代理后，TG 账号登录与消息拉取都会通过该代理连接 Telegram。检测通过代理访问 Cloudflare，不代表 Telegram 一定可用。"
    />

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

    <ElForm
      :model="form"
      :disabled="busy || !!loadError"
      label-width="110px"
      style="max-width: 560px"
      v-loading="loading"
    >
      <ElFormItem label="启用代理">
        <ElSwitch v-model="form.enable" active-value="1" inactive-value="0" />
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

      <ElFormItem>
        <BaseButton
          type="primary"
          :loading="saving"
          :disabled="busy || !!loadError"
          @click="handleSave"
          >保存</BaseButton
        >
        <BaseButton
          class="ml-8px"
          :loading="testing && !checkingSaved"
          :disabled="busy || !!loadError"
          @click="handleTest"
          >测试草稿</BaseButton
        >
        <BaseButton
          class="ml-8px"
          :loading="checkingSaved"
          :disabled="busy || !!loadError || !hasSavedProxy"
          @click="handleTestSaved"
          >测试已保存配置</BaseButton
        >
      </ElFormItem>
    </ElForm>

    <!-- 测试结果 -->
    <div v-if="testResult" class="mt-8px" style="max-width: 560px">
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
    <div class="mt-16px text-14px" style="max-width: 560px">
      <div class="font-600 mb-8px">已保存配置的最近一次检测</div>
      <div v-if="!lastCheckAt" class="text-gray-400">尚未检测</div>
      <div v-else>
        <div>
          结果：
          <span :class="lastCheckOk === '1' ? 'text-green-600' : 'text-red-500'">
            {{ lastCheckOk === '1' ? '连通正常' : '连接失败' }}
          </span>
          <span v-if="lastCheckOk === '1'" class="ml-8px">延迟 {{ lastLatency }} ms</span>
        </div>
        <div class="text-gray-500 text-13px">时间：{{ lastCheckAt }}</div>
        <div v-if="lastError" class="text-red-500 text-13px">错误：{{ lastError }}</div>
      </div>
    </div>
  </ContentWrap>
</template>
