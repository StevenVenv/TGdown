<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { GetTgProxy, SaveTgProxy, TestTgProxy } from '@/api/tgproxy'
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

/** 表单数据 */
const form = ref({
  enable: '0',
  proxy_type: 'socks5',
  host: '',
  port: 1080,
  username: '',
  password: ''
})

/** 是否已保存过密码 */
const hasPassword = ref(false)
const lastCheckAt = ref('')
const lastCheckOk = ref('0')
const lastLatency = ref(0)
const lastError = ref('')

/** 测试结果 */
const testResult = ref<ProxyTestResult | null>(null)

const load = async () => {
  loading.value = true
  try {
    const res = await GetTgProxy()
    if (res) {
      const d = res.data
      form.value = {
        enable: d.enable,
        proxy_type: d.proxy_type,
        host: d.host,
        port: d.port || 1080,
        username: d.username,
        password: ''
      }
      hasPassword.value = d.has_password
      lastCheckAt.value = d.last_check_at || ''
      lastCheckOk.value = d.last_check_ok
      lastLatency.value = d.last_latency
      lastError.value = d.last_error || ''
    }
  } finally {
    loading.value = false
  }
}

/** 测试当前填写的内容（不保存） */
const handleTest = async () => {
  if (!form.value.host.trim()) {
    ElMessage.warning('请填写代理地址')
    return
  }
  testing.value = true
  testResult.value = null
  try {
    const res = await TestTgProxy({
      host: form.value.host,
      port: form.value.port,
      username: form.value.username,
      password: form.value.password
    })
    if (res) {
      testResult.value = res.data
      if (res.data.ok) {
        ElMessage.success(res.data.message)
      }
      // 测试后刷新，取回服务端记录的检测结果
      await load()
    }
  } catch (e: any) {
    const msg = e?.response?.data?.message || e?.message || '测试失败'
    ElMessage.error(msg)
    await load()
  } finally {
    testing.value = false
  }
}

const handleSave = async () => {
  if (!form.value.host.trim()) {
    ElMessage.warning('请填写代理地址')
    return
  }
  saving.value = true
  try {
    await SaveTgProxy({
      enable: form.value.enable,
      proxy_type: form.value.proxy_type,
      host: form.value.host,
      port: form.value.port,
      username: form.value.username,
      // 仅在用户输入了密码时才提交
      password: form.value.password ? form.value.password : undefined,
      remark: ''
    })
    ElMessage.success('保存成功')
    await load()
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || '保存失败')
  } finally {
    saving.value = false
  }
}

onMounted(load)
</script>

<template>
  <ContentWrap>
    <ElAlert
      type="info"
      show-icon
      :closable="false"
      class="mb-16px"
      title="配置 SOCKS5 代理后，TG 账号登录与消息拉取都会通过该代理连接 Telegram。网络连接失败时请先在此测试代理是否可用。"
    />

    <ElForm :model="form" label-width="110px" style="max-width: 560px" v-loading="loading">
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
          :placeholder="hasPassword ? '已保存，留空表示不修改' : '选填'"
        />
      </ElFormItem>

      <ElFormItem>
        <BaseButton type="primary" :loading="saving" @click="handleSave">保存</BaseButton>
        <BaseButton class="ml-8px" :loading="testing" @click="handleTest">测试连通性</BaseButton>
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
      <div class="font-600 mb-8px">最近一次检测</div>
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
