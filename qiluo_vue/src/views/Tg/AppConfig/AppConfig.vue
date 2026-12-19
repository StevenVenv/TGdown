<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { GetTgAppConfig, SaveTgAppConfig } from '@/api/tgappconfig'
import { ContentWrap } from '@/components/ContentWrap'
import { BaseButton } from '@/components/Button'
import { ElAlert, ElMessage, ElForm, ElFormItem, ElInput, ElInputNumber } from 'element-plus'

const loading = ref(false)
const saving = ref(false)
const loadError = ref('')

const form = ref({
  app_id: 2040,
  app_hash: '',
  remark: ''
})

/** 是否已配置过（未配置时展示默认值提示） */
const configured = ref(false)
const savedHashMask = ref('')
const usingFallback = ref(true)
const effectiveAppId = ref(2040)

const load = async () => {
  loading.value = true
  loadError.value = ''
  try {
    const res = await GetTgAppConfig()
    if (res) {
      form.value.app_id = res.data.configured ? res.data.app_id : res.data.effective_app_id
      savedHashMask.value = res.data.app_hash
      configured.value = res.data.configured
      usingFallback.value = res.data.using_fallback
      effectiveAppId.value = res.data.effective_app_id
      form.value.remark = res.data.remark || ''
    }
  } catch (e: any) {
    loadError.value = e?.response?.data?.message || e?.message || '应用配置读取失败，请重试'
  } finally {
    loading.value = false
  }
}

const handleSave = async () => {
  if (loadError.value || loading.value || saving.value) return
  const hash = form.value.app_hash.trim()
  if (hash && !/^[0-9a-fA-F]{32}$/.test(hash)) {
    ElMessage.warning('API Hash 必须是 32 位十六进制字符串')
    return
  }
  if (!configured.value && !hash) {
    ElMessage.warning('首次配置必须输入 API Hash')
    return
  }
  saving.value = true
  try {
    const payload: { app_id: number; app_hash?: string; remark?: string } = {
      app_id: form.value.app_id,
      remark: form.value.remark
    }
    if (hash) payload.app_hash = hash
    await SaveTgAppConfig(payload)
    ElMessage.success('保存成功')
    form.value.app_hash = ''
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
      title="API ID 与 API Hash 是 Telegram 应用的身份凭据，用于登录 TG 账号。可在 my.telegram.org 申请，也可直接使用内置的 Telegram Desktop 公开值。"
    />

    <ElAlert
      v-if="usingFallback"
      type="warning"
      show-icon
      :closable="false"
      class="mb-16px"
      :title="`当前使用内置默认值（API ID ${effectiveAppId}），保存自定义 API Hash 后生效`"
    />

    <ElAlert
      v-if="loadError"
      type="error"
      show-icon
      :closable="false"
      class="mb-16px"
      :title="loadError"
    />

    <ElForm :model="form" label-width="100px" style="max-width: 560px" v-loading="loading">
      <ElFormItem label="API ID">
        <ElInputNumber
          v-model="form.app_id"
          :min="1"
          controls-position="right"
          style="width: 100%"
        />
      </ElFormItem>

      <ElFormItem label="API Hash">
        <ElInput
          v-model="form.app_hash"
          type="password"
          show-password
          :placeholder="
            savedHashMask ? `已保存：${savedHashMask}，留空表示保持不变` : '请输入 32 位 API Hash'
          "
        />
      </ElFormItem>

      <ElFormItem label="备注">
        <ElInput v-model="form.remark" type="textarea" :rows="2" placeholder="选填" />
      </ElFormItem>

      <ElFormItem>
        <BaseButton
          type="primary"
          :loading="saving"
          :disabled="loading || !!loadError"
          @click="handleSave"
          >保存</BaseButton
        >
        <BaseButton class="ml-8px" @click="load">重置</BaseButton>
      </ElFormItem>
    </ElForm>
  </ContentWrap>
</template>
