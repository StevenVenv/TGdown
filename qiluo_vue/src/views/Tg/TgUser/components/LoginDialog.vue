<script setup lang="tsx">
import { ref, watch, onBeforeUnmount } from 'vue'
import { DoTgLogin } from '@/api/tglogin'
import type { LoginMethod, TgLoginParams } from '@/api/tglogin'
import { Dialog } from '@/components/Dialog'
import { BaseButton } from '@/components/Button'
import { ElAlert, ElMessage, ElInput, ElTabs, ElTabPane, ElUpload } from 'element-plus'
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
const qrUrl = ref('')
const qrToken = ref('')
const passwordHint = ref('')
const emit = defineEmits<{ success: [] }>()

/** 手机号登录 */
const phone = ref('')
const smsCode = ref('')
const password = ref('')

const qrCountdown = ref(0)
const countdown = ref(0)
const sessionData = ref('')
const sessionFileName = ref('')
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
  qrUrl.value = ''
  qrToken.value = ''
  passwordHint.value = ''
  smsCode.value = ''
  password.value = ''
  sessionData.value = ''
  sessionFileName.value = ''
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
  try {
    const res = await DoTgLogin({ ...params, id: accountId.value })
    if (current !== generation) return
    if (!res?.data) throw new Error('登录请求失败，请重试')
    const data = res.data
    stopTimers()
    step.value = data.step
    message.value = data.message
    qrUrl.value = data.qr_url || ''
    qrToken.value = data.qr_token || ''
    if (data.step === 'need_qr') {
      if (!qrToken.value || !qrUrl.value) throw new Error('请重新生成二维码')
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
      emit('success')
    }
  } catch (e: any) {
    if (current !== generation) return
    if (params.method === 'qr') {
      const loginError = e?.response?.data?.message || e?.message || e?.msg || ''
      if (loginError.includes('两步验证') || loginError.includes('密码')) {
        method.value = 'qr'
        step.value = 'need_password'
        message.value = loginError
        passwordHint.value = ''
        qrUrl.value = ''
        qrToken.value = ''
        stopTimers()
      } else if (loginError.includes('二维码已过期') || loginError.includes('二维码无效')) {
        reset()
        message.value = loginError
        method.value = 'qr'
      } else {
        // Keep the current QR and let the user retry a temporary network/poll error.
        message.value = loginError || '二维码状态查询失败，请稍后重试'
        pollTimer = setTimeout(startQr, 3000)
      }
    } else if (params.method === 'password') {
      const loginError = e?.response?.data?.message || e?.message || ''
      if (loginError.includes('密码错误')) {
        message.value = loginError
      } else {
        method.value = 'phone'
        step.value = 'init'
        smsCode.value = ''
        password.value = ''
        passwordHint.value = ''
        message.value = '两步验证状态已失效，请重新获取验证码后再登录'
      }
    } else if (params.method === 'phone' && params.code) {
      step.value = 'init'
      smsCode.value = ''
      message.value = '验证码可能已过期，请重新获取后再试'
    }
    ElMessage.error(e?.response?.data?.message || e?.message || e?.msg || '操作失败，请重试')
  } finally {
    if (current === generation) loading.value = false
  }
}

const startQr = () => login({ method: 'qr', qr_token: qrToken.value || undefined })
const sendCode = () => {
  if (!phone.value.trim()) return ElMessage.warning('请输入手机号')
  reset()
  method.value = 'phone'
  visible.value = true
  return login({ method: 'phone', phone: phone.value })
}
const submitCode = () => {
  if (!smsCode.value.trim()) return ElMessage.warning('请输入验证码')
  return login({ method: 'phone', phone: phone.value, code: smsCode.value })
}
const submitPassword = () => {
  if (!password.value) return ElMessage.warning('请输入两步验证密码')
  return login({ method: 'password', password: password.value })
}

/** 读取 session 文件为 base64 */
const onSessionFile = (file: any) => {
  const current = generation
  const reader = new FileReader()
  reader.onload = () => {
    if (current !== generation) return
    const result = reader.result as string
    // 去掉 data:xxx;base64, 前缀
    sessionData.value = result.split(',')[1] || ''
    sessionFileName.value = file.name
    ElMessage.success('文件已读取，请点击导入')
  }
  reader.readAsDataURL(file.raw)
  return false
}

const importSession = () => {
  if (!sessionData.value) return ElMessage.warning('请先选择 session 文件')
  return login({ method: 'session', session_data: sessionData.value })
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
            <ElInput v-model="phone" placeholder="国际格式，如 +8613800138000" />
            <template v-if="step === 'need_code'">
              <ElAlert type="success" :show-icon="false" :title="message" />
              <ElInput
                v-model="smsCode"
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

      <!-- Session 文件导入 -->
      <ElTabPane label="Session 文件" name="session">
        <div class="flex flex-col gap-12px">
          <ElAlert
            type="info"
            :show-icon="false"
            title="此操作仅保存文件。请使用手机号或扫码完成登录。"
          />
          <ElUpload
            :auto-upload="false"
            :show-file-list="false"
            accept=".session,.json"
            :on-change="onSessionFile"
          >
            <BaseButton>选择文件</BaseButton>
          </ElUpload>
          <div v-if="sessionFileName" class="text-13px">已选择：{{ sessionFileName }}</div>
          <BaseButton type="primary" :loading="loading" @click="importSession">
            保存文件
          </BaseButton>
        </div>
      </ElTabPane>
    </ElTabs>

    <!-- 两步验证密码：扫码或手机号登录都可能触发，故置于 Tab 之外通用显示 -->
    <div v-if="step === 'need_password'" class="mt-16px flex flex-col gap-12px">
      <ElAlert type="warning" :show-icon="false" :title="message" />
      <div v-if="passwordHint" class="text-13px">密码提示：{{ passwordHint }}</div>
      <ElInput
        v-model="password"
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
