<script setup lang="tsx">
import { ref, watch, onBeforeUnmount } from 'vue'
import { useVirtualList } from '@vueuse/core'
import { GetTgGroups, GetTgGroupAvatar } from '@/api/tglogin'
import type { TgChatItem } from '@/api/tglogin'
import { Dialog } from '@/components/Dialog'
import { BaseButton } from '@/components/Button'
import { chatTagType } from '../../components/chatType'
import { ElMessage, ElTag, ElEmpty, ElAvatar } from 'element-plus'

const visible = defineModel<boolean>({ default: false })

const accountId = ref('')
const accountName = ref('')
const loading = ref(false)
const list = ref<TgChatItem[]>([])
const avatarCache = new Map<string, string>()
let loadGeneration = 0
const loadError = ref('')

const rowHeight = 53
const {
  list: rows,
  containerProps,
  wrapperProps,
  scrollTo
} = useVirtualList(list, {
  itemHeight: rowHeight,
  overscan: 2
})

// Keep only one image in flight. After scrolling, pick the next item from the new window.
const attempted = new WeakSet<TgChatItem>()
let fetching = false
const loadVisibleAvatars = async () => {
  if (fetching) return
  fetching = true
  try {
    while (visible.value && !loading.value) {
      const item = rows.value.find(
        ({ data }) => data.photo_id !== null && !data.avatar_data_url && !attempted.has(data)
      )?.data
      if (!item) break
      attempted.add(item)
      const id = accountId.value
      const key = [id, item.chat_type, item.peer_id, item.photo_id].join(':')
      const cached = avatarCache.get(key)
      if (cached) {
        item.avatar_data_url = cached
        continue
      }
      const generation = loadGeneration
      try {
        const { data } = await GetTgGroupAvatar({
          id,
          peer_id: item.peer_id,
          chat_type: item.chat_type
        })
        if (generation !== loadGeneration || !data) continue
        if (avatarCache.size >= 128) avatarCache.delete(avatarCache.keys().next().value!)
        avatarCache.set(key, data)
        item.avatar_data_url = data
      } catch {
        // Keep the initial and allow a retry on the next open or sync.
      }
    }
  } finally {
    fetching = false
  }
}
watch([rows, loading], loadVisibleAvatars, { flush: 'post' })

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
  loading.value = false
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
  loading.value = true
  avatarCache.clear()
})

const load = async (refresh = false) => {
  if (loading.value || !visible.value) return
  loadError.value = ''
  const generation = ++loadGeneration
  const currentAccountId = accountId.value
  loading.value = true
  try {
    const res = await GetTgGroups({ id: currentAccountId, ...(refresh ? { refresh: true } : {}) })
    if (res && generation === loadGeneration && currentAccountId === accountId.value) {
      list.value = res.data || []
      scrollTo(0)
      if (refresh) ElMessage.success('同步完成，共 ' + list.value.length + ' 个群组或频道')
    }
  } catch (e: any) {
    if (generation !== loadGeneration || currentAccountId !== accountId.value) return
    loadError.value = e?.response?.data?.message || e?.message || '加载失败，请重试'
    if (list.value.length) ElMessage.error(loadError.value + '，仍显示上次的列表')
  } finally {
    if (generation === loadGeneration) loading.value = false
  }
}

defineExpose({ open })
</script>

<template>
  <Dialog
    v-model="visible"
    :title="`${accountName} · 已加入的群组与频道`"
    width="min(680px, calc(100vw - 32px))"
    fit-content
    max-height="min(490px, calc(100dvh - 160px))"
  >
    <div class="mb-10px flex items-center gap-8px flex-wrap">
      <BaseButton :loading="loading" @click="load(true)">重新同步</BaseButton>
      <span class="text-12px text-gray-400">默认显示上次同步的群组和频道，不含私聊。</span>
    </div>
    <div v-if="loading && !list.length" class="py-40px text-center text-gray-400">加载中...</div>
    <ElEmpty v-else-if="list.length === 0" :description="loadError || '暂无群组或频道'" />
    <div
      v-else
      v-bind="containerProps"
      class="tg-group-list"
      :style="{ height: Math.min(400, list.length * rowHeight) + 'px' }"
    >
      <div v-bind="wrapperProps">
        <div
          v-for="{ data: item } in rows"
          :style="{ height: rowHeight + 'px', boxSizing: 'border-box' }"
          :key="[item.chat_type, item.peer_id].join(':')"
          class="flex items-center justify-between py-8px border-b border-gray-100"
        >
          <div class="flex items-center gap-8px min-w-0">
            <ElAvatar :size="36" :src="item.avatar_data_url || undefined">
              {{ (item.title || '?').slice(0, 1) }}
            </ElAvatar>
            <ElTag :type="chatTagType(item.chat_type)">
              {{ typeMap[item.chat_type] || item.chat_type }}
            </ElTag>
            <span class="font-600 truncate" :title="item.title">{{ item.title || '未命名' }}</span>
            <span v-if="item.username" class="text-12px text-gray-400 truncate"
              >@{{ item.username }}</span
            >
          </div>
          <ElTag type="success">已加入</ElTag>
        </div>
      </div>
    </div>
  </Dialog>
</template>
