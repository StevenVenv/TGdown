<script setup lang="tsx">
import { ref, watch, onBeforeUnmount } from 'vue'
import { DoTgLogin } from '@/api/tglogin'
import type { LoginMethod, TgLoginParams } from '@/api/tglogin'
import { Dialog } from '@/components/Dialog'
import { BaseButton } from '@/components/Button'
import { ElAlert, ElMessage, ElInput, ElTabs, ElTabPane } from 'element-plus'
import { QrcodeCanvas } from 'qrcode.vue'

const visible = defineModel<boolean>({ default: false })

const accountId = ref('')
const accountName = ref('')

/** 当前登录方式 */
const method = ref<LoginMethod>('phone')
/** 流程步骤 */
const step = ref<'init' | 'need_code' | 'need_password' | 'need_qr' | 'success'>('init')
const loading = ref(false)
const message = ref('')
const requestError = ref('')
const qrUrl = ref('')
const qrToken = ref('')
const passwordHint = ref('')
const emit = defineEmits<{ success: [id: string] }>()

/** 手机号登录 */
const phone = ref('')
const smsCode = ref('')
const password = ref('')

const qrCountdown = ref(0)
const countdown = ref(0)
let generation = 0
let pollTimer: ReturnType<typeof setTimeout> | undefined
let timer: ReturnType<typeof setInterval> | undefined

const stopTimers = () => {
  clearTimeout(pollTimer)
  clearInterval(timer)
  qrCountdown.value = 0
  countdown.value = 0
}

const reset = () => {
  generation++
  stopTimers()
  loading.value = false
  step.value = 'init'
  message.value = ''
  requestError.value = ''
  qrUrl.value = ''
  qrToken.value = ''
  passwordHint.value = ''
  smsCode.value = ''
  password.value = ''
}

watch(
  visible,
  (show) => {
    if (!show) reset()
  },
  { flush: 'sync' }
)
onBeforeUnmount(reset)

const open = (id: string, name: string) => {
  reset()
  method.value = 'phone'
  phone.value = ''
  accountId.value = id
  accountName.value = name
  visible.value = true
}

const startCountdown = (target: typeof countdown, seconds: number) => {
  const deadline = Date.now() + seconds * 1000
  target.value = seconds
  timer = setInterval(() => {
    target.value = Math.max(0, Math.ceil((deadline - Date.now()) / 1000))
    if (!target.value) clearInterval(timer)
  }, 1000)
}

const login = async (params: Omit<TgLoginParams, 'id'>) => {
  if (loading.value || !visible.value) return
  const current = generation
  loading.value = true
  requestError.value = ''
  try {
    const res = await DoTgLogin({ ...params, id: accountId.value })
    if (current !== generation) return
    if (!res?.data) throw new Error('登录请求失败，请重试')
    const data = res.data
    if (data.step === 'need_qr' && (!data.qr_token || !data.qr_url)) {
      throw new Error('未收到有效二维码，请重新生成')
    }
    stopTimers()
    step.value = data.step
    message.value = data.message
    qrUrl.value = data.qr_url || ''
    qrToken.value = data.qr_token || ''
    if (data.step === 'need_qr') {
      startCountdown(qrCountdown, data.expires_in ?? 0)
      pollTimer = setTimeout(startQr, 2000)
    } else if (data.step === 'need_code') {
      startCountdown(countdown, 60)
    } else if (data.step === 'need_password') {
      passwordHint.value = data.hint || ''
      smsCode.value = ''
    } else if (data.step === 'success') {
      password.value = ''
      smsCode.value = ''
      ElMessage.success(data.message)
      emit('success', accountId.value)
    }
  } catch (e: any) {
    if (current !== generation) return
    const loginError = e?.response?.data?.message || e?.message || e?.msg || '操作失败，请重试'
    if (params.method === 'qr') {
      if (loginError.includes('开启两步验证') || loginError.includes('SESSION_PASSWORD_NEEDED')) {
        step.value = 'need_password'
        message.value = loginError
        passwordHint.value = ''
        qrUrl.value = ''
        qrToken.value = ''
        stopTimers()
      } else if (
        loginError.includes('二维码已过期') ||
        loginError.includes('二维码无效') ||
        loginError.includes('二维码已被使用') ||
        !qrToken.value ||
        !qrUrl.value
      ) {
        reset()
        method.value = 'qr'
      } else {
        // Retry polling only when a valid QR challenge already exists.
        clearTimeout(pollTimer)
        pollTimer = setTimeout(startQr, 3000)
      }
    } else if (params.method === 'password') {
      if (loginError.includes('重新获取验证码') || loginError.includes('无法恢复登录状态')) {
        reset()
        method.value = 'phone'
      }
      // Wrong passwords and temporary transport failures retain the challenge.
    } else if (params.method === 'phone' && params.code) {
      if (
        loginError.includes('重新获取') ||
        loginError.includes('验证码已过期') ||
        loginError.includes('验证码校验超时')
      ) {
        reset()
      }
      // An ambiguous network failure can be retried without discarding the code.
    }
    requestError.value = loginError
    ElMessage.error(loginError)
  } finally {
    if (current === generation) loading.value = false
  }
}

const startQr = () => login({ method: 'qr', qr_token: qrToken.value || undefined })
const sendCode = () => {
  if (loading.value || !visible.value || countdown.value > 0) return
  if (!phone.value.trim()) return ElMessage.warning('请输入手机号')
  reset()
  method.value = 'phone'
  visible.value = true
  return login({ method: 'phone', phone: phone.value.trim() })
}
const submitCode = () => {
  if (step.value !== 'need_code') return
  if (!smsCode.value.trim()) return ElMessage.warning('请输入验证码')
  return login({ method: 'phone', phone: phone.value, code: smsCode.value })
}
const submitPassword = () => {
  if (step.value !== 'need_password') return
  if (!password.value) return ElMessage.warning('请输入两步验证密码')
  return login({ method: 'password', password: password.value })
}

defineExpose({ open })
</script>

<template>
  <Dialog v-model="visible" :title="`登录 TG 账号 · ${accountName}`" width="560px">
    <ElTabs v-model="method" @tab-change="reset">
      <!-- 手机号登录 -->
      <ElTabPane label="手机号登录" name="phone">
        <div class="flex flex-col gap-12px">
          <ElAlert
            type="info"
            :show-icon="false"
            title="验证码会发送到 Telegram App 内的「官方服务通知」，而不是短信。"
          />
          <ElAlert
            v-if="step === 'init' && message"
            type="warning"
            :show-icon="false"
            :title="message"
          />

          <template v-if="step === 'init' || step === 'need_code'">
            <ElInput
              v-model="phone"
              :disabled="loading || step !== 'init'"
              placeholder="国际格式，如 +8613800138000"
            />
            <template v-if="step === 'need_code'">
              <ElAlert type="success" :show-icon="false" :title="message" />
              <ElInput
                v-model="smsCode"
                :disabled="loading"
                @keyup.enter="submitCode"
                placeholder="请输入 5 位验证码"
                maxlength="6"
                inputmode="numeric"
                @input="(v: string) => (smsCode = v.replace(/\D/g, ''))"
              />
              <BaseButton type="primary" :loading="loading" @click="submitCode">
                提交验证码
              </BaseButton>
            </template>
            <BaseButton
              v-if="step === 'need_code'"
              :disabled="countdown > 0"
              :loading="loading"
              @click="sendCode"
            >
              {{ countdown > 0 ? `重新发送（${countdown}s）` : '重新发送验证码' }}
            </BaseButton>
            <BaseButton v-else type="primary" :loading="loading" @click="sendCode">
              发送验证码
            </BaseButton>
          </template>
        </div>
      </ElTabPane>

      <!-- 扫码登录 -->
      <ElTabPane label="扫码登录" name="qr">
        <div class="flex flex-col items-center gap-12px">
          <template v-if="step === 'need_qr' && qrUrl">
            <div class="p-12px bg-white rounded">
              <QrcodeCanvas :value="qrUrl" :size="200" level="M" />
            </div>
            <div class="text-13px text-gray-500">
              {{ message }}
              <span v-if="qrCountdown > 0" class="ml-4px text-orange-500">
                （{{ qrCountdown }} 秒后自动刷新）
              </span>
            </div>
            <div class="text-13px text-gray-500">
              <i
                class="inline-block w-6px h-6px mr-4px bg-green-500 rounded-full animate-pulse"
              ></i>
              正在等待扫码，扫完后将自动登录
            </div>
          </template>
          <template v-else-if="step === 'init'">
            <ElAlert
              type="info"
              :show-icon="false"
              title="点击下方按钮生成二维码，然后用 Telegram 手机端扫一扫确认登录。"
            />
            <BaseButton type="primary" :loading="loading" @click="startQr"> 生成二维码 </BaseButton>
          </template>
        </div>
      </ElTabPane>
    </ElTabs>

    <ElAlert
      v-if="requestError"
      type="error"
      :closable="false"
      :title="requestError"
      class="mt-12px"
    />

    <!-- 两步验证密码：扫码或手机号登录都可能触发，故置于 Tab 之外通用显示 -->
    <div v-if="step === 'need_password'" class="mt-16px flex flex-col gap-12px">
      <ElAlert type="warning" :show-icon="false" :title="message" />
      <div v-if="passwordHint" class="text-13px">密码提示：{{ passwordHint }}</div>
      <ElInput
        v-model="password"
        :disabled="loading"
        type="password"
        show-password
        placeholder="请输入两步验证密码"
        @keyup.enter="submitPassword"
      />
      <BaseButton type="primary" :loading="loading" @click="submitPassword">提交密码</BaseButton>
    </div>

    <ElAlert
      v-if="step === 'success'"
      type="success"
      :show-icon="false"
      :title="message"
      class="mt-12px"
    />
  </Dialog>
</template>
