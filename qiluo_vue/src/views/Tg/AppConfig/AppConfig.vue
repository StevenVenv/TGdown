<script setup lang="ts">
import { computed, ref, onMounted, onBeforeUnmount } from 'vue'
import { GetTgAppConfig, SaveTgAppConfig } from '@/api/tgappconfig'
import TgPage from '@/views/Tg/components/TgPage.vue'
import { BaseButton } from '@/components/Button'
import { ElAlert, ElMessage, ElForm, ElFormItem, ElInput, ElInputNumber, ElTag } from 'element-plus'

const loading = ref(false)
const saving = ref(false)
const loadError = ref('')
const busy = computed(() => loading.value || saving.value)
let active = true

const form = ref({
  app_id: 2040 as number | undefined,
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
    if (!active) return
    if (!res?.data) throw new Error('应用配置读取失败，请重试')
    form.value.app_hash = ''
    form.value.app_id = res.data.configured ? res.data.app_id : res.data.effective_app_id
    savedHashMask.value = res.data.app_hash
    configured.value = res.data.configured
    usingFallback.value = res.data.using_fallback
    effectiveAppId.value = res.data.effective_app_id
    form.value.remark = res.data.remark || ''
  } catch (e: any) {
    if (!active) return
    loadError.value = e?.response?.data?.message || e?.message || '应用配置读取失败，请重试'
  } finally {
    if (active) loading.value = false
  }
}

const handleSave = async () => {
  if (loadError.value || loading.value || saving.value) return
  if (
    !Number.isInteger(form.value.app_id) ||
    Number(form.value.app_id) < 1 ||
    Number(form.value.app_id) > 2147483647
  ) {
    ElMessage.warning('API ID 必须是 1 至 2147483647 之间的整数')
    return
  }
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
      app_id: Number(form.value.app_id),
      remark: form.value.remark
    }
    if (hash) payload.app_hash = hash
    await SaveTgAppConfig(payload)
    if (!active) return
    ElMessage.success('保存成功')
    form.value.app_hash = ''
    await load()
  } catch (e: any) {
    if (active) ElMessage.error(e?.response?.data?.message || e?.message || '保存失败')
  } finally {
    if (active) saving.value = false
  }
}

const handleReset = () => {
  if (!busy.value) return load()
}

onMounted(load)
onBeforeUnmount(() => {
  active = false
})
</script>

<template>
  <TgPage
    title="应用设置"
    description="管理 TG 账号登录使用的 Telegram 应用凭据。"
    icon="vi-ep:setting"
  >
    <template #actions>
      <BaseButton :disabled="busy" @click="handleReset">重新加载</BaseButton>
    </template>
    <ElAlert
      type="info"
      show-icon
      :closable="false"
      class="mb-16px"
      title="API ID 与 API Hash 是 Telegram 应用的身份凭据，用于登录 TG 账号。可在 my.telegram.org 申请，也可直接使用内置的 Telegram Desktop 公开值。"
    />

    <ElAlert
      v-if="!loading && !loadError && usingFallback"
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

    <div class="tg-app-config__layout">
      <section class="tg-app-config__section" aria-labelledby="tg-app-config-credentials">
        <h2 id="tg-app-config-credentials" class="tg-app-config__heading">应用凭据</h2>
        <p class="tg-app-config__description"
          >填写你在 my.telegram.org 申请的 API ID 与 API Hash。</p
        >
        <ElForm
          :model="form"
          :disabled="busy || !!loadError"
          label-position="top"
          class="tg-app-config__form"
          v-loading="loading"
        >
          <ElFormItem label="API ID">
            <ElInputNumber
              v-model="form.app_id"
              :min="1"
              :max="2147483647"
              :precision="0"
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
                savedHashMask
                  ? `已保存：${savedHashMask}，留空表示保持不变`
                  : '请输入 32 位 API Hash'
              "
            />
            <p class="tg-app-config__field-help">{{
              configured
                ? '留空会保留已保存的 API Hash。'
                : '首次配置需要填写 32 位十六进制 API Hash。'
            }}</p>
          </ElFormItem>

          <ElFormItem label="备注">
            <ElInput v-model="form.remark" type="textarea" :rows="2" placeholder="选填" />
          </ElFormItem>

          <ElFormItem class="tg-app-config__actions">
            <BaseButton
              type="primary"
              :loading="saving"
              :disabled="loading || !!loadError"
              @click="handleSave"
              >保存</BaseButton
            >
            <BaseButton class="ml-8px" :disabled="busy" @click="handleReset">重置</BaseButton>
          </ElFormItem>
        </ElForm>
      </section>

      <aside
        class="tg-app-config__section tg-app-config__status"
        aria-labelledby="tg-app-config-status"
        aria-live="polite"
      >
        <h2 id="tg-app-config-status" class="tg-app-config__heading">当前生效配置</h2>
        <p v-if="loading" class="tg-app-config__description">正在读取应用配置…</p>
        <p v-else-if="loadError" class="tg-app-config__description"
          >配置读取失败，请点击「重新加载」。</p
        >
        <template v-else>
          <ElTag :type="usingFallback ? 'warning' : 'success'" effect="light">{{
            usingFallback ? '使用内置默认值' : '已配置自定义凭据'
          }}</ElTag>
          <dl class="tg-app-config__details">
            <div
              ><dt>API ID</dt><dd>{{ effectiveAppId }}</dd></div
            >
            <div
              ><dt>API Hash</dt><dd class="tg-app-config__hash">{{ savedHashMask || '—' }}</dd></div
            >
          </dl>
          <p class="tg-app-config__description"
            >此处展示服务端已保存并生效的值。编辑表单后，点击「保存」才会更新配置。</p
          >
        </template>
        <div class="tg-app-config__note">
          <h3>填写提示</h3>
          <p>API Hash 以掩码展示。点击「重置」会重新读取服务端配置，并清空尚未保存的输入。</p>
        </div>
      </aside>
    </div>
  </TgPage>
</template>

<style scoped lang="less">
.tg-app-config__layout {
  display: grid;
  grid-template-columns: minmax(0, 1.4fr) minmax(260px, 1fr);
  align-items: start;
  gap: 20px;
}

.tg-app-config__section {
  min-width: 0;
  padding: 24px;
  border: 1px solid var(--el-border-color-lighter);
  border-radius: 12px;
}

.tg-app-config__heading {
  margin: 0 0 8px;
  color: var(--el-text-color-primary);
  font-size: 16px;
  font-weight: 600;
}

.tg-app-config__description {
  margin: 0 0 20px;
  color: var(--el-text-color-secondary);
  font-size: 13px;
  line-height: 1.7;
}

.tg-app-config__form {
  max-width: 640px;
}

.tg-app-config__field-help {
  margin: 6px 0 0;
  color: var(--el-text-color-secondary);
  font-size: 12px;
  line-height: 1.7;
}

.tg-app-config__actions {
  margin-bottom: 0;

  :deep(.el-form-item__content) {
    gap: 10px;
  }

  :deep(.el-button + .el-button) {
    margin-left: 0;
  }
}

.tg-app-config__status {
  background: var(--el-fill-color-lighter);
}

.tg-app-config__details {
  margin: 20px 0;
  font-size: 13px;

  > div {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 12px 0;
    border-bottom: 1px solid var(--el-border-color-lighter);
  }

  dt {
    min-width: 64px;
    color: var(--el-text-color-secondary);
  }

  dd {
    min-width: 0;
    margin: 0;
    color: var(--el-text-color-primary);
    overflow-wrap: anywhere;
  }
}

.tg-app-config__hash {
  font-family: monospace;
}

.tg-app-config__note {
  padding-top: 16px;
  border-top: 1px solid var(--el-border-color-lighter);

  h3 {
    margin: 0 0 8px;
    font-size: 13px;
    font-weight: 600;
  }

  p {
    margin: 0;
    color: var(--el-text-color-secondary);
    font-size: 13px;
    line-height: 1.7;
  }
}

@media (max-width: 900px) {
  .tg-app-config__layout {
    grid-template-columns: minmax(0, 1fr);
  }
}

@media (max-width: 600px) {
  .tg-app-config__section {
    padding: 16px;
  }
}
</style>
