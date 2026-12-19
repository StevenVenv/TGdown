<script setup lang="tsx">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import {
  ElAlert,
  ElAvatar,
  ElDialog,
  ElEmpty,
  ElInput,
  ElInputNumber,
  ElMessage,
  ElMessageBox,
  ElOption,
  ElSelect,
  ElSegmented,
  ElTable,
  ElTableColumn,
  ElTag
} from 'element-plus'
import { ContentWrap } from '@/components/ContentWrap'
import { BaseButton } from '@/components/Button'
import { GetTgAccountList } from '@/api/tgaccount'
import type { TgAccountType } from '@/api/tgaccount'
import { GetTgGroupAvatar, GetTgGroups } from '@/api/tglogin'
import type { TgChatItem } from '@/api/tglogin'
import { GetTgBotChatList } from '@/api/tgbotchat'
import type { TgBotChatType } from '@/api/tgbotchat'
import {
  CreateTgDownloadTask,
  DeleteTgDownloadTask,
  GetTgDownloadTaskDetail,
  GetTgDownloadTasks,
  PauseTgDownloadTask,
  ResumeTgDownloadTask,
  GetTgDownloadTemplates
} from '@/api/tgdownload'
import type { TgDownloadRecord, TgDownloadTask, TgDownloadTemplate } from '@/api/tgdownload'

const accounts = ref<TgAccountType[]>([])
const router = useRouter()
const taskSearch = ref('')
const loading = ref(false)
const error = ref('')
const taskDialogVisible = ref(false)
const taskAccountId = ref('')
const taskGroups = ref<TgChatItem[]>([])
const taskGroupKey = ref('')
const targetGroupKey = ref('')
const taskGroupsLoading = ref(false)
const uploadAccountId = ref('')
const uploadGroups = ref<TgChatItem[]>([])
const uploadGroupsLoading = ref(false)
const templates = ref<TgDownloadTemplate[]>([])
const selectedTemplateId = ref('')
const taskLimit = ref(50)
const taskOrder = ref<'asc' | 'desc'>('desc')
const creatingTask = ref(false)
const tasksLoading = ref(false)
const tasks = ref<TgDownloadTask[]>([])
const deletingTask = ref<string | null>(null)
const taskActionId = ref<string | null>(null)
const detailDialogVisible = ref(false)
const detailLoading = ref(false)
const detailTask = ref<TgDownloadTask | null>(null)
const detailRecords = ref<TgDownloadRecord[]>([])
const detailRelationFilter = ref<{ type: 'album' | 'reply'; value: string | number } | null>(null)
const avatarCache = new Map<string, string>()
let taskGroupsGeneration = 0
let uploadGroupsGeneration = 0
let taskPollTimer: ReturnType<typeof window.setInterval> | undefined

const taskSelectedGroup = computed(() => {
  const [peerId, chatType] = taskGroupKey.value.split(':')
  return taskGroups.value.find((item) => item.peer_id === peerId && item.chat_type === chatType)
})
const targetSelectedGroup = computed(() => {
  const [peerId, chatType] = targetGroupKey.value.split(':')
  return uploadGroups.value.find((item) => item.peer_id === peerId && item.chat_type === chatType)
})
const botAccounts = ref<TgAccountType[]>([])
const targetChats = ref<TgBotChatType[]>([])
const selectedBotId = ref('')
const selectedTargetChatId = ref('')
const targetChatsLoading = ref(false)
const selectedTemplate = computed(() =>
  templates.value.find((template) => template.id === selectedTemplateId.value)
)
const templatePublishes = computed(
  () =>
    selectedTemplate.value?.rules?.publish_mode !== undefined &&
    selectedTemplate.value.rules.publish_mode !== 'none'
)
const uploadMode = computed(() => selectedTemplate.value?.rules?.upload_mode || 'account')
const usesAccountUpload = computed(() => uploadMode.value === 'account')
const selectedTargetChat = computed(() =>
  targetChats.value.find((chat) => chat.chat_id === selectedTargetChatId.value)
)
const albumGroups = computed(() => {
  const groups = new Map<string, TgDownloadRecord[]>()
  for (const record of detailRecords.value) {
    if (!record.grouped_id) continue
    const group = groups.get(record.grouped_id) || []
    group.push(record)
    groups.set(record.grouped_id, group)
  }
  return Array.from(groups, ([groupId, records]) => ({
    groupId,
    records,
    totalSize: records.reduce((total, record) => total + (record.size || 0), 0)
  }))
    .filter((group) => group.records.length > 1)
    .sort((left, right) => right.records.length - left.records.length)
})
const replyRelations = computed(() =>
  detailRecords.value
    .filter((record) => record.reply_to_message_id != null)
    .map((record) => ({
      record,
      target: detailRecords.value.find(
        (candidate) => candidate.message_id === record.reply_to_message_id
      )
    }))
)
const taskRecordMessageIds = computed(
  () => new Set(detailRecords.value.map((record) => record.message_id))
)
const visibleDetailRecords = computed(() => {
  const filter = detailRelationFilter.value
  if (!filter) return detailRecords.value
  if (filter.type === 'album') {
    return detailRecords.value.filter((record) => record.grouped_id === filter.value)
  }
  const targetMessageId = Number(filter.value)
  return detailRecords.value.filter(
    (record) =>
      record.message_id === targetMessageId || record.reply_to_message_id === targetMessageId
  )
})
const filteredTasks = computed(() => {
  const query = taskSearch.value.trim().toLowerCase()
  if (!query) return tasks.value
  return tasks.value.filter((task) =>
    [
      task.task_id,
      task.account_id,
      task.peer_id,
      task.chat_type,
      task.status,
      task.current_file_name || ''
    ]
      .join(' ')
      .toLowerCase()
      .includes(query)
  )
})
const accountName = (id: string) => accounts.value.find((item) => item.id === id)?.name || id
const groupInitial = (group?: TgChatItem) => (group?.title || '?').slice(0, 1)
const goToTemplates = () => router.push({ name: 'TgDownloadTemplates' })

const loadAccounts = async () => {
  loading.value = true
  try {
    const [sourceRes, botRes] = await Promise.all([
      GetTgAccountList({
        page_num: 1,
        page_size: 100,
        account_type: 'tg',
        status: '0'
      }),
      GetTgAccountList({ page_num: 1, page_size: 100, account_type: 'bot', status: '0' })
    ])
    accounts.value = sourceRes.data.list || []
    botAccounts.value = botRes.data.list || []
  } catch (e: any) {
    error.value = e?.response?.data?.message || e?.message || '加载 TG 账号失败'
  } finally {
    loading.value = false
  }
}
const loadTasks = async () => {
  tasksLoading.value = true
  try {
    const res = await GetTgDownloadTasks()
    tasks.value = res.data?.list || []
  } catch (e: any) {
    error.value = e?.response?.data?.message || e?.message || '加载下载任务失败'
  } finally {
    tasksLoading.value = false
  }
}
const loadTemplates = async () => {
  try {
    const res = await GetTgDownloadTemplates()
    templates.value = res.data?.list || []
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || e?.message || '加载任务模板失败')
  }
}
const loadGroupAvatars = async (
  groups: TgChatItem[],
  accountId: string,
  isCurrent: () => boolean
) => {
  for (const group of groups) {
    if (!isCurrent()) return
    const key = accountId + ':' + group.peer_id + ':' + group.chat_type
    if (avatarCache.has(key)) {
      group.avatar_data_url = avatarCache.get(key)
      continue
    }
    try {
      const res = await GetTgGroupAvatar({
        id: accountId,
        peer_id: group.peer_id,
        chat_type: group.chat_type
      })
      if (!isCurrent()) return
      const avatar = res.data || undefined
      if (avatar) avatarCache.set(key, avatar)
      group.avatar_data_url = avatar
    } catch {}
  }
}
const loadTaskGroups = async () => {
  const generation = ++taskGroupsGeneration
  taskGroupsLoading.value = true
  taskGroups.value = []
  taskGroupKey.value = ''
  try {
    const res = await GetTgGroups({ id: taskAccountId.value })
    if (generation !== taskGroupsGeneration) return
    taskGroups.value = res.data || []
    void loadGroupAvatars(
      taskGroups.value,
      taskAccountId.value,
      () => generation === taskGroupsGeneration
    )
    const first = taskGroups.value[0]
    if (first) taskGroupKey.value = first.peer_id + ':' + first.chat_type
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || e?.message || '加载任务群组失败')
  } finally {
    if (generation === taskGroupsGeneration) taskGroupsLoading.value = false
  }
}
const loadUploadGroups = async () => {
  const accountId = uploadAccountId.value || taskAccountId.value
  const generation = ++uploadGroupsGeneration
  uploadGroupsLoading.value = true
  uploadGroups.value = []
  targetGroupKey.value = ''
  if (!accountId) {
    uploadGroupsLoading.value = false
    return
  }
  try {
    const res = await GetTgGroups({ id: accountId })
    if (generation !== uploadGroupsGeneration) return
    uploadGroups.value = res.data || []
    void loadGroupAvatars(
      uploadGroups.value,
      accountId,
      () => generation === uploadGroupsGeneration
    )
    const first = uploadGroups.value[0]
    if (first) targetGroupKey.value = first.peer_id + ':' + first.chat_type
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || e?.message || '加载上传账号群组失败')
  } finally {
    if (generation === uploadGroupsGeneration) uploadGroupsLoading.value = false
  }
}
const loadTargetChats = async () => {
  selectedTargetChatId.value = ''
  targetChats.value = []
  if (!selectedBotId.value) return
  targetChatsLoading.value = true
  try {
    const response = await GetTgBotChatList({
      bot_id: selectedBotId.value,
      page_num: 1,
      page_size: 200
    })
    targetChats.value = response.data?.list || []
    const first = targetChats.value[0]
    if (first) selectedTargetChatId.value = first.chat_id
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || e?.message || '加载机器人目标群组失败')
  } finally {
    targetChatsLoading.value = false
  }
}
const openTaskDialog = async (preferredTemplateId?: string) => {
  if (!accounts.value.length) return
  taskAccountId.value = accounts.value[0].id
  taskLimit.value = 50
  taskOrder.value = 'desc'
  selectedBotId.value = botAccounts.value[0]?.id || ''
  uploadAccountId.value = accounts.value[0]?.id || ''
  selectedTargetChatId.value = ''
  targetGroupKey.value = ''
  const routeTemplateId = preferredTemplateId || router.currentRoute.value.query.template_id
  selectedTemplateId.value = typeof routeTemplateId === 'string' ? routeTemplateId : ''
  taskDialogVisible.value = true
  await Promise.all([loadAccounts(), loadTemplates()])
  await Promise.all([loadTaskGroups(), loadUploadGroups()])
  if (selectedTemplateId.value) applySelectedTemplate(selectedTemplateId.value)
  if (selectedBotId.value) await loadTargetChats()
}
const applySelectedTemplate = (templateId?: string) => {
  selectedTemplateId.value = templateId || ''
  if (!templateId) return
  const template = templates.value.find((item) => item.id === templateId)
  if (!template) return
  taskLimit.value = template.initial_limit
  taskOrder.value = template.order
}
const handleTaskAccountChange = async (value: string) => {
  taskAccountId.value = value
  await loadTaskGroups()
}
const handleUploadAccountChange = async (value: string) => {
  uploadAccountId.value = value
  await loadUploadGroups()
}
const handleTaskBotChange = async (value: string) => {
  selectedBotId.value = value
  await loadTargetChats()
}
const createTask = async () => {
  if (
    !taskSelectedGroup.value ||
    !taskAccountId.value ||
    (templatePublishes.value &&
      (usesAccountUpload.value ? !targetSelectedGroup.value : !selectedTargetChat.value)) ||
    creatingTask.value
  )
    return
  creatingTask.value = true
  try {
    await CreateTgDownloadTask({
      account_id: taskAccountId.value,
      upload_account_id:
        templatePublishes.value && usesAccountUpload.value ? uploadAccountId.value : undefined,
      peer_id: taskSelectedGroup.value.peer_id,
      chat_type: taskSelectedGroup.value.chat_type,
      limit: taskLimit.value,
      order: taskOrder.value,
      monitor: true,
      template_id: selectedTemplateId.value || undefined,
      bot_id: templatePublishes.value && !usesAccountUpload.value ? selectedBotId.value : undefined,
      target_chat_id: templatePublishes.value
        ? usesAccountUpload.value
          ? targetSelectedGroup.value?.peer_id
          : selectedTargetChat.value?.chat_id
        : undefined,
      target_chat_type: templatePublishes.value
        ? usesAccountUpload.value
          ? targetSelectedGroup.value?.chat_type
          : selectedTargetChat.value?.chat_type
        : undefined
    })
    taskDialogVisible.value = false
    ElMessage.success('任务已创建并开始监听')
    await loadTasks()
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || e?.message || '创建任务失败')
  } finally {
    creatingTask.value = false
  }
}
const deleteTask = async (task: TgDownloadTask) => {
  if (deletingTask.value) return
  deletingTask.value = task.task_id
  try {
    await DeleteTgDownloadTask({ task_id: task.task_id })
    tasks.value = tasks.value.filter((item) => item.task_id !== task.task_id)
    ElMessage.success('任务已删除')
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || e?.message || '删除任务失败')
  } finally {
    deletingTask.value = null
  }
}
const toggleTaskPause = async (task: TgDownloadTask) => {
  if (taskActionId.value) return
  if (
    task.status === 'error' ||
    (task.status === 'paused' && task.rules?.publish_mode && task.rules.publish_mode !== 'none')
  ) {
    try {
      await ElMessageBox.confirm(
        '继续前请先核对目标群。若上次发布中断，Telegram 中可能已有部分封面或媒体；再次发布可能产生重复内容。',
        '确认继续发布任务',
        { type: 'warning', confirmButtonText: '确认继续', cancelButtonText: '取消' }
      )
    } catch {
      return
    }
  }
  taskActionId.value = task.task_id
  try {
    if (task.status === 'paused' || task.status === 'pausing' || task.status === 'error') {
      await ResumeTgDownloadTask({ task_id: task.task_id })
      ElMessage.success('任务已继续')
    } else {
      await PauseTgDownloadTask({ task_id: task.task_id })
      ElMessage.success(
        task.status === 'running' ? '已请求暂停，当前媒体处理完成后生效' : '任务已暂停'
      )
    }
    await loadTasks()
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || e?.message || '更新任务状态失败')
  } finally {
    taskActionId.value = null
  }
}
const openTaskDetail = async (task: TgDownloadTask) => {
  detailTask.value = task
  detailRecords.value = []
  detailRelationFilter.value = null
  detailDialogVisible.value = true
  detailLoading.value = true
  try {
    const res = await GetTgDownloadTaskDetail({ task_id: task.task_id })
    detailTask.value = res.data?.task || task
    detailRecords.value = res.data?.records || []
  } catch (e: any) {
    ElMessage.error(e?.response?.data?.message || e?.message || '加载下载记录失败')
  } finally {
    detailLoading.value = false
  }
}
const recordStatusLabel = (status: string) =>
  ({
    pending: '等待中',
    downloading: '下载中',
    downloaded: '已下载',
    skipped: '已跳过',
    failed: '失败'
  })[status] || status
const recordStatusType = (status: string) =>
  status === 'downloaded'
    ? 'success'
    : status === 'failed'
      ? 'danger'
      : status === 'skipped'
        ? 'warning'
        : 'info'
const recordMediaTypeLabel = (mediaType: string) =>
  ({ image: '图片', video: '视频', sticker: '贴纸', file: '文件', document: '文件' })[mediaType] ||
  mediaType
const formatFileSize = (size?: number | null) => {
  if (size == null || !Number.isFinite(size)) return '未知'
  if (size < 1024) return `${size} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let value = size / 1024
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  return `${value.toFixed(value >= 10 ? 1 : 2)} ${units[unit]}`
}
const displayFileName = (fileName: string) =>
  fileName.split(/[\\/]/).filter(Boolean).pop() || fileName
const filterByAlbum = (groupId: string) => {
  detailRelationFilter.value = { type: 'album', value: groupId }
}
const filterByReply = (messageId: number) => {
  detailRelationFilter.value = { type: 'reply', value: messageId }
}
const replyTargetExists = (messageId: number) => taskRecordMessageIds.value.has(messageId)
const albumGroupSize = (groupId?: string | null) =>
  groupId ? albumGroups.value.find((group) => group.groupId === groupId)?.records.length || 1 : 0
onMounted(() => {
  void Promise.all([loadAccounts(), loadTasks(), loadTemplates()]).then(() => {
    const routeTemplateId = router.currentRoute.value.query.template_id
    if (typeof routeTemplateId === 'string' && routeTemplateId) {
      void openTaskDialog(routeTemplateId)
    }
  })
  taskPollTimer = window.setInterval(() => {
    if (!tasksLoading.value) void loadTasks()
  }, 5000)
})
onUnmounted(() => {
  if (taskPollTimer) window.clearInterval(taskPollTimer)
})
</script>

<template>
  <ContentWrap>
    <ElAlert
      type="info"
      :closable="false"
      show-icon
      class="mb-12px"
      title="媒体下载任务管理：创建任务时选择账号、群组、首次回溯数量和下载顺序；之后持续监听新媒体。"
    />
    <div class="tg-download__toolbar">
      <BaseButton type="primary" @click="goToTemplates">管理任务模板</BaseButton>
    </div>
    <ElAlert v-if="error" type="error" :closable="false" class="mb-12px" :title="error" />
    <div class="tg-download__toolbar">
      <ElInput
        v-model="taskSearch"
        clearable
        placeholder="搜索任务 ID、账号、群组或状态"
        class="tg-download__search"
      />
      <BaseButton type="primary" :disabled="!accounts.length" @click="openTaskDialog"
        >创建任务</BaseButton
      >
      <BaseButton :loading="tasksLoading" @click="loadTasks">刷新任务</BaseButton>
    </div>
    <ElEmpty
      v-if="!filteredTasks.length && !tasksLoading"
      :description="taskSearch ? '没有匹配的任务' : '暂无下载任务，点击创建任务开始'"
    />
    <div v-else class="tg-download__task-list">
      <div v-for="task in filteredTasks" :key="task.task_id" class="tg-download__task">
        <div class="tg-download__task-main"
          ><strong>{{ accountName(task.account_id) }} · {{ task.peer_id }}</strong
          ><span>目标 {{ task.target_count ?? task.limit }} 个</span
          ><span>已下载 {{ task.downloaded_count ?? 0 }} 个</span
          ><span v-if="task.deduplicated_count">去重 {{ task.deduplicated_count }} 个</span
          ><span v-if="task.current_file_name" class="tg-download__task-current"
            >当前：{{ task.current_file_name }}</span
          ><span v-if="task.template_name">模板：{{ task.template_name }}</span
          ><span>{{ task.order === 'asc' ? '正序（旧 → 新）' : '倒序（新 → 旧）' }}</span
          ><span>持续监听新媒体</span
          ><ElTag
            :type="
              task.status === 'error'
                ? 'danger'
                : task.status === 'completed'
                  ? 'success'
                  : task.status === 'paused'
                    ? 'warning'
                    : 'info'
            "
            >{{
              task.status === 'monitoring'
                ? '监听中'
                : task.status === 'running'
                  ? '执行中'
                  : task.status === 'completed'
                    ? '已完成'
                    : task.status === 'pausing'
                      ? '暂停中'
                      : task.status === 'paused'
                        ? '已暂停'
                        : task.status === 'error'
                          ? '失败'
                          : '等待中'
            }}</ElTag
          ><span v-if="task.error" class="tg-download__task-error">{{ task.error }}</span></div
        >
        <div class="tg-download__task-actions"
          ><BaseButton
            v-if="task.status !== 'completed'"
            size="small"
            :loading="taskActionId === task.task_id"
            :disabled="task.status === 'pausing'"
            @click="toggleTaskPause(task)"
            >{{
              task.status === 'error'
                ? '重试'
                : task.status === 'pausing'
                  ? '暂停中'
                  : task.status === 'paused'
                    ? '继续'
                    : '暂停'
            }}</BaseButton
          ><BaseButton size="small" @click="openTaskDetail(task)">下载记录</BaseButton
          ><BaseButton
            type="danger"
            size="small"
            :loading="deletingTask === task.task_id"
            @click="deleteTask(task)"
            >删除</BaseButton
          ></div
        >
      </div>
    </div>
    <ElDialog v-model="taskDialogVisible" title="创建下载任务" width="460px" destroy-on-close>
      <div class="tg-download__dialog-field"
        ><span class="tg-download__dialog-label">下载账号</span
        ><ElSelect
          :model-value="taskAccountId"
          :loading="loading"
          class="tg-download__dialog-select"
          @update:model-value="handleTaskAccountChange"
          ><ElOption
            v-for="account in accounts"
            :key="account.id"
            :label="account.name"
            :value="account.id" /></ElSelect
      ></div>
      <div class="tg-download__dialog-field"
        ><span class="tg-download__dialog-label">目标群组</span
        ><ElSelect
          v-model="taskGroupKey"
          :loading="taskGroupsLoading"
          placeholder="选择群组或频道"
          class="tg-download__dialog-select"
          ><ElOption
            v-for="group in taskGroups"
            :key="group.peer_id + ':' + group.chat_type"
            :label="group.title || '未命名'"
            :value="group.peer_id + ':' + group.chat_type" /></ElSelect
      ></div>
      <div class="tg-download__dialog-field"
        ><span class="tg-download__dialog-label">任务模板</span
        ><ElSelect
          :model-value="selectedTemplateId"
          clearable
          placeholder="默认规则或选择模板"
          class="tg-download__dialog-select"
          @update:model-value="applySelectedTemplate"
          ><ElOption
            v-for="template in templates"
            :key="template.id"
            :label="template.name"
            :value="template.id"
        /></ElSelect>
      </div>
      <template v-if="templatePublishes && usesAccountUpload">
        <div class="tg-download__dialog-field">
          <span class="tg-download__dialog-label">上传账号</span>
          <ElSelect
            v-model="uploadAccountId"
            :loading="loading"
            class="tg-download__dialog-select"
            @change="handleUploadAccountChange"
          >
            <ElOption
              v-for="account in accounts"
              :key="account.id"
              :label="account.name"
              :value="account.id"
            />
          </ElSelect>
        </div>
        <div class="tg-download__dialog-field">
          <span class="tg-download__dialog-label">发布目标</span>
          <ElSelect
            v-model="targetGroupKey"
            :loading="uploadGroupsLoading"
            placeholder="选择该账号已加入的群组或频道"
            class="tg-download__dialog-select"
          >
            <ElOption
              v-for="group in uploadGroups"
              :key="group.peer_id + ':' + group.chat_type"
              :label="group.title || '未命名'"
              :value="group.peer_id + ':' + group.chat_type"
            />
          </ElSelect>
        </div>
      </template>
      <template v-else-if="templatePublishes">
        <div class="tg-download__dialog-field">
          <span class="tg-download__dialog-label">上传机器人</span>
          <ElSelect
            v-model="selectedBotId"
            :loading="loading"
            placeholder="选择上传机器人"
            class="tg-download__dialog-select"
            @change="handleTaskBotChange"
          >
            <ElOption v-for="bot in botAccounts" :key="bot.id" :label="bot.name" :value="bot.id" />
          </ElSelect>
        </div>
        <div class="tg-download__dialog-field">
          <span class="tg-download__dialog-label">发布目标</span>
          <ElSelect
            v-model="selectedTargetChatId"
            :loading="targetChatsLoading"
            placeholder="选择机器人已同步的群组或频道"
            class="tg-download__dialog-select"
          >
            <ElOption
              v-for="chat in targetChats"
              :key="chat.chat_id"
              :label="chat.title || chat.username || chat.chat_id"
              :value="chat.chat_id"
            />
          </ElSelect>
        </div>
      </template>
      <div class="tg-download__dialog-target"
        ><ElAvatar :size="36" :src="taskSelectedGroup?.avatar_data_url || undefined">{{
          groupInitial(taskSelectedGroup)
        }}</ElAvatar
        ><strong>{{ taskSelectedGroup?.title || '未命名' }}</strong></div
      >
      <div class="tg-download__dialog-field"
        ><span class="tg-download__dialog-label">首次回溯数量</span
        ><ElInputNumber v-model="taskLimit" :min="1" :max="5000" controls-position="right"
      /></div>
      <div class="tg-download__dialog-field tg-download__dialog-order"
        ><span class="tg-download__dialog-label">下载顺序</span
        ><ElSegmented
          v-model="taskOrder"
          :options="[
            { label: '倒序（新 → 旧）', value: 'desc' },
            { label: '正序（旧 → 新）', value: 'asc' }
          ]"
      /></div>
      <ElAlert
        type="info"
        :closable="false"
        class="mb-12px"
        title="任务创建后会持续监听该群组的新媒体，每 15 秒检查一次；点击任务上的“暂停”可停止。"
      />
      <template #footer
        ><BaseButton @click="taskDialogVisible = false">取消</BaseButton
        ><BaseButton
          type="primary"
          :loading="creatingTask"
          :disabled="
            !taskSelectedGroup ||
            (templatePublishes && (usesAccountUpload ? !targetSelectedGroup : !selectedTargetChat))
          "
          @click="createTask"
          >确认创建</BaseButton
        ></template
      >
    </ElDialog>
    <ElDialog v-model="detailDialogVisible" title="详细下载记录" width="1100px" destroy-on-close>
      <div class="tg-download__detail-summary"
        ><span>目标 {{ detailTask?.target_count ?? detailTask?.limit ?? 0 }} 个</span
        ><span>已下载 {{ detailTask?.downloaded_count ?? 0 }} 个</span
        ><span>去重 {{ detailTask?.deduplicated_count ?? 0 }} 个</span
        ><span>持续监听中 · 每 15 秒增量扫描，每批最多 200 个媒体</span
        ><span
          >相册组 {{ albumGroups.length }} 组 /
          {{ albumGroups.reduce((sum, group) => sum + group.records.length, 0) }} 个文件</span
        ></div
      >
      <div v-if="albumGroups.length" class="tg-download__album-panel">
        <div class="tg-download__relation-heading">相册分组</div>
        <div class="tg-download__album-groups">
          <button
            v-for="group in albumGroups"
            :key="group.groupId"
            type="button"
            class="tg-download__album-chip"
            :class="
              detailRelationFilter?.type === 'album' && detailRelationFilter.value === group.groupId
                ? 'is-active'
                : ''
            "
            :title="`相册组 ${group.groupId}，${group.records.length} 个文件，合计 ${formatFileSize(group.totalSize)}`"
            @click="filterByAlbum(group.groupId)"
          >
            <span>相册 · {{ group.records.length }} 项</span>
            <small>{{ formatFileSize(group.totalSize) }}</small>
          </button>
        </div>
      </div>
      <details v-if="replyRelations.length" class="tg-download__reply-panel">
        <summary>回复关联 · {{ replyRelations.length }} 条</summary>
        <div class="tg-download__reply-list">
          <div
            v-for="relation in replyRelations"
            :key="`${relation.record.message_id}-${relation.record.reply_to_message_id}`"
            class="tg-download__reply-item"
          >
            <button
              type="button"
              class="tg-download__reply-link"
              @click="filterByReply(relation.record.reply_to_message_id!)"
            >
              消息 #{{ relation.record.message_id }} 回复 #{{ relation.record.reply_to_message_id }}
            </button>
            <span>{{ relation.target ? '目标在本任务记录中' : '目标不在本任务记录中' }}</span>
          </div>
        </div>
      </details>
      <div v-if="detailRelationFilter" class="tg-download__active-filter">
        <span
          >当前筛选：{{
            detailRelationFilter.type === 'album'
              ? `相册组 ${detailRelationFilter.value}`
              : `回复链 #${detailRelationFilter.value}`
          }}</span
        >
        <BaseButton size="small" @click="detailRelationFilter = null">显示全部记录</BaseButton>
      </div>
      <ElTable :data="visibleDetailRecords" border stripe v-loading="detailLoading" max-height="460"
        ><ElTableColumn prop="message_id" label="消息 ID" width="100" /><ElTableColumn
          label="文件名"
          min-width="220"
          show-overflow-tooltip
          ><template #default="{ row }">{{
            displayFileName(row.file_name)
          }}</template></ElTableColumn
        ><ElTableColumn label="类型" width="90"
          ><template #default="{ row }">{{
            recordMediaTypeLabel(row.media_type)
          }}</template></ElTableColumn
        ><ElTableColumn label="消息文字" min-width="240" show-overflow-tooltip
          ><template #default="{ row }">{{ row.caption?.trim() || '—' }}</template></ElTableColumn
        ><ElTableColumn label="大小" width="100"
          ><template #default="{ row }">{{ formatFileSize(row.size) }}</template></ElTableColumn
        ><ElTableColumn label="关联" min-width="170" show-overflow-tooltip
          ><template #default="{ row }">
            <div class="tg-download__relation-cell">
              <ElTag
                v-if="row.grouped_id"
                effect="plain"
                class="tg-download__relation-link"
                :title="`相册组 ID：${row.grouped_id}`"
                @click="filterByAlbum(row.grouped_id)"
                >相册 · {{ albumGroupSize(row.grouped_id) }} 项</ElTag
              >
              <ElTag
                v-if="row.reply_to_message_id != null"
                effect="plain"
                :type="replyTargetExists(row.reply_to_message_id) ? 'primary' : 'info'"
                class="tg-download__relation-link"
                :title="
                  replyTargetExists(row.reply_to_message_id)
                    ? `跳到本任务消息 ${row.reply_to_message_id}`
                    : `目标消息 ${row.reply_to_message_id} 不在本任务记录中`
                "
                @click="filterByReply(row.reply_to_message_id)"
                >回复 #{{ row.reply_to_message_id
                }}{{ replyTargetExists(row.reply_to_message_id) ? '' : '（未下载）' }}</ElTag
              >
              <span v-if="!row.grouped_id && row.reply_to_message_id == null">—</span>
            </div>
          </template></ElTableColumn
        ><ElTableColumn label="状态" width="100"
          ><template #default="{ row }"
            ><ElTag :type="recordStatusType(row.status)">{{
              recordStatusLabel(row.status)
            }}</ElTag></template
          ></ElTableColumn
        ><ElTableColumn label="去重" width="80"
          ><template #default="{ row }">{{
            row.deduplicated ? '是' : '否'
          }}</template></ElTableColumn
        ><ElTableColumn prop="date" label="消息时间" width="180" /><ElTableColumn
          prop="error"
          label="错误"
          min-width="180"
          show-overflow-tooltip
      /></ElTable>
    </ElDialog>
  </ContentWrap>
</template>

<style lang="less">
.tg-download__toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 14px;
}
.tg-download__search {
  flex: 1;
  max-width: 420px;
}
.tg-download__task-list {
  display: grid;
  gap: 8px;
}
.tg-download__task {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  border: 1px solid var(--el-border-color-lighter);
  border-radius: 4px;
}
.tg-download__task-main {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
}
.tg-download__task-main > span {
  color: var(--el-text-color-secondary);
  font-size: 12px;
}
.tg-download__task-actions {
  display: flex;
  gap: 6px;
  flex-shrink: 0;
}
.tg-download__task-current {
  max-width: 220px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tg-download__task-error {
  color: var(--el-color-danger) !important;
}
.tg-download__dialog-field {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 16px;
}
.tg-download__dialog-label {
  color: var(--el-text-color-regular);
  white-space: nowrap;
}
.tg-download__dialog-select {
  width: 280px;
}
.tg-download__dialog-target {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  margin-bottom: 16px;
  background: var(--el-fill-color-light);
  border-radius: 4px;
}
.tg-download__dialog-order {
  align-items: flex-start;
}
.tg-download__detail-summary {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
  margin-bottom: 12px;
  color: var(--el-text-color-secondary);
}
.tg-download__album-panel,
.tg-download__reply-panel {
  padding: 10px 12px;
  margin-bottom: 10px;
  border: 1px solid var(--el-border-color-lighter);
  border-radius: 6px;
  background: var(--el-fill-color-lighter);
}
.tg-download__relation-heading {
  margin-bottom: 8px;
  color: var(--el-text-color-regular);
  font-weight: 600;
}
.tg-download__album-groups,
.tg-download__reply-list {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.tg-download__album-chip {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  color: var(--el-text-color-regular);
  border: 1px solid var(--el-border-color);
  border-radius: 16px;
  background: var(--el-bg-color);
  cursor: pointer;
}
.tg-download__album-chip:hover,
.tg-download__album-chip.is-active {
  color: var(--el-color-primary);
  border-color: var(--el-color-primary);
}
.tg-download__album-chip small,
.tg-download__reply-item > span {
  color: var(--el-text-color-secondary);
}
.tg-download__reply-panel summary {
  color: var(--el-text-color-regular);
  cursor: pointer;
}
.tg-download__reply-panel[open] summary {
  margin-bottom: 10px;
}
.tg-download__reply-item {
  display: flex;
  align-items: center;
  gap: 8px;
}
.tg-download__reply-link {
  padding: 0;
  color: var(--el-color-primary);
  border: 0;
  background: transparent;
  cursor: pointer;
}
.tg-download__active-filter {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 10px;
  margin-bottom: 8px;
  color: var(--el-color-primary);
  border-radius: 4px;
  background: var(--el-color-primary-light-9);
}
.tg-download__relation-cell {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}
.tg-download__relation-link {
  cursor: pointer;
}
</style>
