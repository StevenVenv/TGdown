<script setup lang="tsx">
import { ref, watch, onBeforeUnmount } from 'vue'
import { GetTgGroups, GetTgGroupAvatar } from '@/api/tglogin'
import type { TgChatItem } from '@/api/tglogin'
import { Dialog } from '@/components/Dialog'
import { BaseButton } from '@/components/Button'
import { ElAlert, ElMessage, ElTag, ElEmpty, ElAvatar } from 'element-plus'

const visible = defineModel<boolean>({ default: false })

const accountId = ref('')
const accountName = ref('')
const loading = ref(false)
const list = ref<TgChatItem[]>([])
const avatarCache = new Map<string, string>()
let loadGeneration = 0

/** 类型中文映射 */
const typeMap: Record<string, string> = {
  channel: '频道',
  group: '群组',
  supergroup: '超级群组'
}

/** 打开弹窗并加载群组列表 */
const open = async (id: string, name: string) => {
  loadGeneration++
  accountId.value = id
  accountName.value = name
  list.value = []
  visible.value = true
  await load()
}

watch(
  visible,
  (show) => {
    if (!show) {
      loadGeneration++
      loading.value = false
    }
  },
  { flush: 'sync' }
)
onBeforeUnmount(() => {
  loadGeneration++
  avatarCache.clear()
})

const load = async () => {
  const generation = ++loadGeneration
  const currentAccountId = accountId.value
  loading.value = true
  try {
    const res = await GetTgGroups({ id: accountId.value })
    if (res && generation === loadGeneration && currentAccountId === accountId.value) {
      list.value = res.data || []
      const items = list.value
      // Fetch in small batches after rendering the list; avatar failures are non-fatal.
      let cursor = 0
      const loadAvatar = async () => {
        while (cursor < items.length) {
          if (generation !== loadGeneration || currentAccountId !== accountId.value) return
          const item = items[cursor++]
          const key = [currentAccountId, item.chat_type, item.peer_id].join(':')
          if (avatarCache.has(key)) {
            item.avatar_data_url = avatarCache.get(key)
            continue
          }
          try {
            const avatar = await GetTgGroupAvatar({
              id: currentAccountId,
              peer_id: item.peer_id,
              chat_type: item.chat_type
            })
            const dataUrl = avatar.data || undefined
            if (dataUrl) avatarCache.set(key, dataUrl)
            if (generation === loadGeneration && currentAccountId === accountId.value) {
              item.avatar_data_url = dataUrl
            }
          } catch {
            // A missing or temporarily unavailable avatar falls back to the initial.
          }
        }
      }
      void Promise.all(Array.from({ length: Math.min(1, items.length) }, loadAvatar))
      if (!list.value.length) {
        ElMessage.info('未发现群组，请确认该账号已登录并已加入群组/频道')
      }
    }
  } catch (e: any) {
    if (generation !== loadGeneration || currentAccountId !== accountId.value) return
    ElMessage.error(e?.message || '加载失败')
    list.value = []
  } finally {
    if (generation === loadGeneration) loading.value = false
  }
}

defineExpose({ open })
</script>

<template>
  <Dialog v-model="visible" :title="`${accountName} · 已加入的群组与频道`" width="680px">
    <ElAlert
      type="info"
      :show-icon="false"
      class="mb-12px"
      title="此处展示该账号对话列表中的群组与频道（不含私聊）。若为空，请先确认账号已登录且已加入群组。"
    />
    <div class="mb-10px">
      <BaseButton :loading="loading" @click="load">刷新</BaseButton>
    </div>

    <div v-if="loading" class="py-40px text-center text-gray-400">加载中...</div>
    <ElEmpty v-else-if="list.length === 0" description="暂无群组" />
    <div v-else class="max-h-400px overflow-auto">
      <div
        v-for="item in list"
        :key="[item.chat_type, item.peer_id].join(':')"
        class="flex items-center justify-between py-8px border-b border-gray-100"
      >
        <div class="flex items-center gap-8px min-w-0">
          <ElAvatar :size="36" :src="item.avatar_data_url || undefined">
            {{ (item.title || '?').slice(0, 1) }}
          </ElAvatar>
          <ElTag :type="item.chat_type === 'channel' ? 'danger' : 'info'">
            {{ typeMap[item.chat_type] || item.chat_type }}
          </ElTag>
          <span class="font-600">{{ item.title || '未命名' }}</span>
          <span v-if="item.username" class="text-12px text-gray-400">@{{ item.username }}</span>
        </div>
        <ElTag type="success">已加入</ElTag>
      </div>
    </div>
  </Dialog>
</template>
