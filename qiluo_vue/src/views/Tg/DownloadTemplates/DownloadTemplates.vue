<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import type { Ref } from 'vue'
import {
  ElCheckbox,
  ElCheckboxGroup,
  ElDialog,
  ElDivider,
  ElEmpty,
  ElInput,
  ElInputNumber,
  ElMessage,
  ElMessageBox,
  ElOption,
  ElRadio,
  ElRadioButton,
  ElRadioGroup,
  ElSelect,
  ElSwitch,
  ElTable,
  ElTableColumn,
  ElTabPane,
  ElTabs,
  ElTag
} from 'element-plus'
import { useRouter } from 'vue-router'
import { BaseButton } from '@/components/Button'
import { ContentWrap } from '@/components/ContentWrap'
import {
  DeleteTgDownloadTemplate,
  GetTgDownloadTemplates,
  GetTgKeywordLibraries,
  SaveTgKeywordLibrary,
  SaveTgDownloadTemplate
} from '@/api/tgdownload'
import type {
  TgDownloadTemplate,
  TgDownloadTemplatePayload,
  TgKeywordLibrary,
  TgTemplateRules
} from '@/api/tgdownload'
import { GetTgAccountList } from '@/api/tgaccount'
import { GetTgGroups } from '@/api/tglogin'
import type { TgAccountType } from '@/api/tgaccount'
import type { TgChatItem } from '@/api/tglogin'

const router = useRouter()
const loading = ref(false)
const loadError = ref('')
let active = true
let listGeneration = 0
let librariesGeneration = 0
let accountsGeneration = 0
const saving = ref(false)
const deletingId = ref<string | null>(null)
const templates = ref<TgDownloadTemplate[]>([])
const dialogVisible = ref(false)
const activeTab = ref('download')
const keywordDraft = ref('')
const excludeKeywordDraft = ref('')
const keywordLibraries = ref<TgKeywordLibrary[]>([])
const libraryDialogVisible = ref(false)
const librarySaving = ref(false)
const libraryForm = reactive<{ id?: string; name: string; keywords: string[] }>({
  name: '',
  keywords: []
})
const libraryKeywordDraft = ref('')
const tgAccounts = ref<TgAccountType[]>([])
const previewGroups = ref<TgChatItem[]>([])
const previewGroupsLoading = ref(false)
let previewGroupsGeneration = 0
let editorGeneration = 0
let libraryGeneration = 0
const mediaOptions = [
  { label: '图片', value: 'image' },
  { label: '视频', value: 'video' },
  { label: '贴纸', value: 'sticker' },
  { label: '文件', value: 'file' }
]
const defaultRules = (): TgTemplateRules => ({
  version: 1,
  download_mode: 'both',
  backfill_mode: 'count',
  backfill_date: null,
  group_mode: 'auto',
  keyword_scope: 'group',
  include_album_siblings: true,
  exclude_keywords: [],
  min_size_mb: 0,
  max_size_mb: 0,
  filename_mode: 'original',
  filename_template: '{date}_{index}_{original_filename}',
  video_mode: 'original',
  video_width: 0,
  video_crf: 23,
  image_format: 'original',
  image_quality: 90,
  image_max_width: 0,
  checksum: 'none',
  checksum_mode: 'none',
  checksum_rewrite: false,
  cleanup_local_files: false,
  keyword_library_id: null,
  block_links: false,
  caption_mode: 'original',
  caption_template: '{original_caption}',
  caption_replacements: [],
  hashtag_mode: 'preserve',
  cover_source: 'auto',
  cover_layout: 'landscape',
  cover_count: 4,
  publish_mode: 'none',
  upload_mode: 'account',
  video_send_mode: 'video',
  image_send_mode: 'photo',
  bot_api_url: 'https://api.telegram.org',
  send_interval_secs: 1,
  retry_limit: 3,
  preview_enabled: false,
  preview_duration_secs: 10,
  preview_frame_count: 9,
  preview_account_id: null,
  preview_target_chat_id: null,
  preview_target_chat_type: 'channel',
  preview_caption_mode: 'original',
  preview_send_interval_secs: 2,
  frame_mode: 'count',
  frame_interval_secs: 60
})
const form = reactive<TgDownloadTemplatePayload>({
  name: '',
  remark: '',
  initial_limit: 50,
  order: 'desc',
  media_types: [],
  caption_keywords: [],
  rules: defaultRules()
})
const rules = computed(() => form.rules || defaultRules())
const isForwardMode = computed(() => rules.value.publish_mode === 'forward')
watch(
  () => rules.value.publish_mode,
  (mode) => {
    if (mode === 'forward') {
      rules.value.upload_mode = 'account'
      rules.value.preview_enabled = false
    }
    if (mode === 'none' || mode === 'forward') rules.value.cleanup_local_files = false
  }
)
const addTag = (target: string[], draft: Ref<string>) => {
  const value = draft.value.trim()
  if (value && !target.includes(value)) target.push(value)
  draft.value = ''
}
const removeTag = (target: string[], index: number) => target.splice(index, 1)
const handleKeywordKeydown = (event: KeyboardEvent) => {
  if (event.isComposing || (event.key !== 'Enter' && event.key !== ',')) return
  event.preventDefault()
  addTag(form.caption_keywords, keywordDraft)
}
const handleExcludeKeydown = (event: KeyboardEvent) => {
  if (event.isComposing || (event.key !== 'Enter' && event.key !== ',')) return
  event.preventDefault()
  addTag(rules.value.exclude_keywords, excludeKeywordDraft)
}
const checksumMode = (value?: TgTemplateRules | null): TgTemplateRules['checksum'] => {
  const mode = value?.checksum_mode || value?.checksum || 'none'
  return mode === 'record' ? value?.checksum || 'none' : mode
}
const normalizeRules = (value?: TgTemplateRules | null): TgTemplateRules => ({
  ...defaultRules(),
  ...(value || {}),
  backfill_mode: value?.backfill_mode || 'count',
  backfill_date: value?.backfill_date || null,
  group_mode: value?.group_mode || 'auto',
  exclude_keywords: [...(value?.exclude_keywords || [])],
  checksum_mode: checksumMode(value),
  checksum_rewrite: value?.checksum_rewrite || false,
  cleanup_local_files:
    Boolean(value?.publish_mode && !['none', 'forward'].includes(value.publish_mode)) &&
    Boolean(value?.cleanup_local_files),
  keyword_library_id: value?.keyword_library_id || null,
  block_links: value?.block_links || false,
  hashtag_mode: value?.hashtag_mode || 'preserve',
  cover_layout: value?.cover_layout || 'landscape',
  upload_mode: value?.upload_mode || 'account',
  preview_enabled: value?.publish_mode !== 'forward' && Boolean(value?.preview_enabled),
  preview_duration_secs: value?.preview_duration_secs ?? 10,
  preview_frame_count: value?.preview_frame_count ?? 9,
  preview_account_id: value?.preview_account_id ?? null,
  preview_target_chat_id: value?.preview_target_chat_id ?? null,
  preview_target_chat_type: value?.preview_target_chat_type ?? 'channel',
  preview_caption_mode: value?.preview_caption_mode ?? 'original',
  preview_send_interval_secs: value?.preview_send_interval_secs ?? 2,
  frame_mode: value?.frame_mode ?? 'count',
  frame_interval_secs: value?.frame_interval_secs ?? 60,
  caption_replacements: value?.caption_replacements?.map((item) => ({ ...item })) || []
})
const loadPreviewAccounts = async () => {
  const generation = ++accountsGeneration
  try {
    const res = await GetTgAccountList({
      page_num: 1,
      page_size: 100,
      account_type: 'tg',
      status: '0'
    })
    if (active && generation === accountsGeneration) tgAccounts.value = res.data?.list || []
  } catch (e: any) {
    if (!active || generation !== accountsGeneration) return
    ElMessage.error(e?.response?.data?.message || e?.message || '加载发送账号失败')
  }
}
const loadPreviewGroups = async () => {
  const generation = ++previewGroupsGeneration
  const currentRules = rules.value
  const accountId = currentRules.preview_account_id
  previewGroups.value = []
  previewGroupsLoading.value = false
  if (!dialogVisible.value || !accountId) return
  const isCurrent = () =>
    generation === previewGroupsGeneration &&
    dialogVisible.value &&
    currentRules === rules.value &&
    accountId === rules.value.preview_account_id
  previewGroupsLoading.value = true
  try {
    const res = await GetTgGroups({ id: accountId })
    if (!isCurrent()) return
    previewGroups.value = res.data || []
  } catch (e: any) {
    if (!isCurrent()) return
    ElMessage.error(e?.response?.data?.message || e?.message || '加载发送群组失败')
  } finally {
    if (isCurrent()) previewGroupsLoading.value = false
  }
}
const handlePreviewAccountChange = () => {
  rules.value.preview_target_chat_id = null
  rules.value.preview_target_chat_type = null
}
const previewTargetKey = computed({
  get: () =>
    rules.value.preview_target_chat_id && rules.value.preview_target_chat_type
      ? [rules.value.preview_target_chat_id, rules.value.preview_target_chat_type].join(':')
      : '',
  set: (value: string) => {
    const [id, type] = value.split(':')
    rules.value.preview_target_chat_id = id || null
    rules.value.preview_target_chat_type =
      type === 'group' || type === 'supergroup' || type === 'channel' ? type : null
  }
})
watch(
  [dialogVisible, () => form.rules, () => rules.value.preview_account_id],
  () => void loadPreviewGroups()
)
watch(
  dialogVisible,
  () => {
    editorGeneration++
    if (!dialogVisible.value) {
      previewGroupsGeneration++
      previewGroupsLoading.value = false
      libraryDialogVisible.value = false
    }
  },
  { flush: 'sync' }
)
watch(libraryDialogVisible, () => libraryGeneration++, { flush: 'sync' })
onBeforeUnmount(() => {
  active = false
  listGeneration++
  librariesGeneration++
  accountsGeneration++
  previewGroupsGeneration++
  editorGeneration++
  libraryGeneration++
})
const loadTemplates = async () => {
  const generation = ++listGeneration
  loading.value = true
  try {
    const res = await GetTgDownloadTemplates()
    if (!active || generation !== listGeneration) return
    templates.value = res.data?.list || []
    loadError.value = ''
  } catch (e: any) {
    if (active && generation === listGeneration) {
      loadError.value = e?.response?.data?.message || e?.message || '加载任务模板失败'
      ElMessage.error(loadError.value)
    }
  } finally {
    if (active && generation === listGeneration) loading.value = false
  }
}
const loadKeywordLibraries = async () => {
  const generation = ++librariesGeneration
  try {
    const res = await GetTgKeywordLibraries()
    if (!active || generation !== librariesGeneration) return
    keywordLibraries.value = res.data?.list || []
  } catch (e: any) {
    if (!active || generation !== librariesGeneration) return
    ElMessage.error(e?.response?.data?.message || e?.message || '加载词库失败')
  }
}
const openLibraryDialog = () => {
  libraryForm.id = undefined
  libraryForm.name = ''
  libraryForm.keywords = []
  libraryKeywordDraft.value = ''
  libraryDialogVisible.value = true
}
const addLibraryKeyword = () => {
  const value = libraryKeywordDraft.value.trim()
  if (value && !libraryForm.keywords.includes(value)) libraryForm.keywords.push(value)
  libraryKeywordDraft.value = ''
}
const handleLibraryKeywordKeydown = (event: KeyboardEvent) => {
  if (event.key !== 'Enter' || event.isComposing) return
  event.preventDefault()
  addLibraryKeyword()
}
const saveLibrary = async () => {
  if (librarySaving.value) return
  addLibraryKeyword()
  if (!libraryForm.name.trim() || !libraryForm.keywords.length) return
  const currentEditor = editorGeneration
  const currentLibrary = libraryGeneration
  librarySaving.value = true
  try {
    const res = await SaveTgKeywordLibrary({
      id: libraryForm.id,
      name: libraryForm.name.trim(),
      keywords: [...libraryForm.keywords]
    })
    if (!active) return
    await loadKeywordLibraries()
    if (!active) return
    if (currentEditor === editorGeneration && currentLibrary === libraryGeneration) {
      rules.value.keyword_library_id = res.data.id
      libraryDialogVisible.value = false
    }
    ElMessage.success('词库已保存')
  } catch (e: any) {
    if (active) ElMessage.error(e?.response?.data?.message || e?.message || '保存词库失败')
  } finally {
    librarySaving.value = false
  }
}
const resetForm = () => {
  form.id = undefined
  form.name = ''
  form.remark = ''
  form.initial_limit = 50
  form.order = 'desc'
  form.media_types = []
  form.caption_keywords = []
  form.rules = defaultRules()
  keywordDraft.value = ''
  excludeKeywordDraft.value = ''
  activeTab.value = 'download'
}
const openCreate = () => {
  resetForm()
  dialogVisible.value = true
}
const openEdit = (template: TgDownloadTemplate) => {
  form.id = template.id
  form.name = template.name
  form.remark = template.remark || ''
  form.initial_limit = template.initial_limit
  form.order = template.order
  form.media_types = [...template.media_types]
  form.caption_keywords = [...template.caption_keywords]
  form.rules = normalizeRules(template.rules)
  keywordDraft.value = ''
  excludeKeywordDraft.value = ''
  activeTab.value = 'download'
  dialogVisible.value = true
}
const copyTemplate = (template: TgDownloadTemplate) => {
  openEdit(template)
  form.id = undefined
  form.name = template.name + ' 副本'
  ElMessage.info('已复制模板配置，请确认后保存')
}
const saveTemplate = async () => {
  if (!form.name.trim() || saving.value) return
  addTag(form.caption_keywords, keywordDraft)
  addTag(rules.value.exclude_keywords, excludeKeywordDraft)
  const currentEditor = editorGeneration
  saving.value = true
  try {
    const currentRules = normalizeRules(form.rules)
    currentRules.exclude_keywords = [...rules.value.exclude_keywords]
    currentRules.checksum = checksumMode(currentRules)
    await SaveTgDownloadTemplate({
      ...form,
      name: form.name.trim(),
      remark: form.remark?.trim() || undefined,
      caption_keywords: [...form.caption_keywords],
      rules: currentRules
    })
    if (!active) return
    if (currentEditor === editorGeneration) dialogVisible.value = false
    ElMessage.success('模板已保存')
    await loadTemplates()
  } catch (e: any) {
    if (active) ElMessage.error(e?.response?.data?.message || e?.message || '保存模板失败')
  } finally {
    saving.value = false
  }
}
const deleteTemplate = async (template: TgDownloadTemplate) => {
  if (deletingId.value) return
  deletingId.value = template.id
  try {
    await ElMessageBox.confirm('确认删除模板“' + template.name + '”？', '删除任务模板', {
      type: 'warning',
      confirmButtonText: '删除',
      cancelButtonText: '取消'
    })
  } catch (action) {
    deletingId.value = null
    if (active && action !== 'cancel' && action !== 'close') ElMessage.error('删除确认失败')
    return
  }
  try {
    if (!active) return
    await DeleteTgDownloadTemplate({ id: template.id })
    if (!active) return
    templates.value = templates.value.filter((item) => item.id !== template.id)
    ElMessage.success('模板已删除')
  } catch (e: any) {
    if (active) ElMessage.error(e?.response?.data?.message || e?.message || '删除模板失败')
  } finally {
    deletingId.value = null
  }
}
const addReplacement = () => rules.value.caption_replacements.push({ from: '', to: '' })
const removeReplacement = (index: number) => rules.value.caption_replacements.splice(index, 1)
const applyPreset = (preset: 'download' | 'publish' | 'forward') => {
  if (preset === 'download') {
    rules.value.publish_mode = 'none'
    rules.value.preview_enabled = false
    rules.value.cleanup_local_files = false
    rules.value.download_mode = 'both'
    rules.value.group_mode = 'auto'
    rules.value.include_album_siblings = true
    rules.value.checksum = 'none'
    rules.value.checksum_mode = 'none'
    return
  }
  if (preset === 'forward') {
    rules.value.publish_mode = 'forward'
    rules.value.upload_mode = 'account'
    rules.value.group_mode = 'auto'
    return
  }
  rules.value.publish_mode = 'cover_reply'
  rules.value.cover_source = 'auto'
  rules.value.cover_count = 4
  rules.value.video_send_mode = 'video'
  rules.value.image_send_mode = 'photo'
}
const mediaLabel = (types: string[]) =>
  types.length
    ? mediaOptions
        .filter((item) => types.includes(item.value))
        .map((item) => item.label)
        .join('、')
    : '全部媒体'
const rulesLabel = (template: TgDownloadTemplate) => {
  const current = normalizeRules(template.rules)
  if (current.publish_mode === 'none') {
    return current.preview_enabled ? '下载并发布视频预览' : '下载到本地'
  }
  if (current.publish_mode === 'forward') return '原样转发'
  return current.publish_mode === 'cover_reply' ? '下载并封面回复' : '下载并发布'
}
const backfillLabel = (template: TgDownloadTemplate) => {
  const current = normalizeRules(template.rules)
  if (current.backfill_mode === 'all') return '全部历史'
  if (current.backfill_mode === 'date') {
    return current.backfill_date ? `按日期 ${current.backfill_date}` : '按日期'
  }
  return `${template.initial_limit} 条`
}
onMounted(() => {
  void loadTemplates()
  void loadKeywordLibraries()
  void loadPreviewAccounts()
})
</script>

<template>
  <ContentWrap>
    <div class="tg-template__toolbar"
      ><BaseButton @click="router.push({ name: 'TgDownloadMedia' })">返回媒体下载</BaseButton
      ><BaseButton type="primary" @click="openCreate">新建模板</BaseButton
      ><BaseButton :loading="loading" @click="loadTemplates">刷新</BaseButton></div
    >
    <ElEmpty
      v-if="!templates.length && !loading"
      description="还没有任务模板，先创建一个下载或发布规则。"
    />
    <ElTable v-else :data="templates" border stripe v-loading="loading"
      ><ElTableColumn prop="name" label="模板名称" min-width="150" /><ElTableColumn
        prop="remark"
        label="说明"
        min-width="180"
        show-overflow-tooltip
      /><ElTableColumn label="下载规则" min-width="230"
        ><template #default="{ row }"
          ><div
            >{{ backfillLabel(row as TgDownloadTemplate) }} ·
            {{ row.order === 'asc' ? '旧到新' : '新到旧' }}</div
          ><div class="tg-template__muted"
            >{{ mediaLabel(row.media_types) }} · {{ rulesLabel(row as TgDownloadTemplate) }}</div
          ></template
        ></ElTableColumn
      ><ElTableColumn label="标题关键词" min-width="180" show-overflow-tooltip
        ><template #default="{ row }">{{
          row.caption_keywords.join('、') || '全部媒体'
        }}</template></ElTableColumn
      ><ElTableColumn label="操作" width="290" fixed="right"
        ><template #default="{ row }"
          ><div class="tg-template__actions"
            ><BaseButton size="small" @click="openEdit(row as TgDownloadTemplate)">编辑</BaseButton
            ><BaseButton size="small" @click="copyTemplate(row as TgDownloadTemplate)"
              >复制</BaseButton
            ><BaseButton
              size="small"
              type="danger"
              :loading="deletingId === row.id"
              @click="deleteTemplate(row as TgDownloadTemplate)"
              >删除</BaseButton
            ></div
          ></template
        ></ElTableColumn
      ></ElTable
    >
    <ElDialog
      v-model="dialogVisible"
      :title="form.id ? '编辑任务模板' : '新建任务模板'"
      width="920px"
      destroy-on-close
      class="tg-template__dialog"
    >
      <div class="tg-template__editor"
        ><div class="tg-template__editor-main"
          ><div class="tg-template__identity"
            ><ElInput
              v-model="form.name"
              maxlength="80"
              show-word-limit
              placeholder="模板名称，例如：视频合集自动发布" /><ElInput
              v-model="form.remark"
              maxlength="255"
              placeholder="用途说明"
          /></div>
          <ElTabs v-model="activeTab" type="card">
            <ElTabPane label="下载规则" name="download"
              ><div class="tg-template__field"
                ><span>执行模式</span
                ><ElRadioGroup v-model="rules.download_mode"
                  ><ElRadioButton label="history">历史下载</ElRadioButton
                  ><ElRadioButton label="monitor">持续监听</ElRadioButton
                  ><ElRadioButton label="both">历史并监听</ElRadioButton></ElRadioGroup
                ></div
              ><div class="tg-template__field"
                ><span>历史回溯方式</span
                ><ElRadioGroup v-model="rules.backfill_mode"
                  ><ElRadio label="count">按数量</ElRadio><ElRadio label="all">全部历史</ElRadio
                  ><ElRadio label="date">按日期</ElRadio></ElRadioGroup
                ></div
              ><div v-if="rules.backfill_mode === 'count'" class="tg-template__field"
                ><span>回溯媒体数量</span
                ><ElInputNumber
                  v-model="form.initial_limit"
                  :min="1"
                  :max="5000"
                  controls-position="right" /></div
              ><div v-if="rules.backfill_mode === 'date'" class="tg-template__field"
                ><span>回溯起始日期</span><ElInput v-model="rules.backfill_date" type="date" /></div
              ><div class="tg-template__field"
                ><span>下载顺序</span
                ><ElRadioGroup v-model="form.order"
                  ><ElRadioButton label="desc">新到旧</ElRadioButton
                  ><ElRadioButton label="asc">旧到新</ElRadioButton></ElRadioGroup
                ></div
              ><div class="tg-template__field tg-template__field--vertical"
                ><span>媒体类型</span
                ><ElCheckboxGroup v-model="form.media_types"
                  ><ElCheckbox v-for="item in mediaOptions" :key="item.value" :value="item.value">{{
                    item.label
                  }}</ElCheckbox></ElCheckboxGroup
                ></div
              ><div class="tg-template__field tg-template__field--vertical"
                ><span>标题关键词，输入后按回车添加</span
                ><ElInput
                  v-model="keywordDraft"
                  placeholder="输入关键词后按回车"
                  @keydown="handleKeywordKeydown"
                  ><template #suffix><span>Enter 添加</span></template></ElInput
                ><div class="tg-template__tags"
                  ><ElTag
                    v-for="(tag, index) in form.caption_keywords"
                    :key="tag"
                    closable
                    @close="removeTag(form.caption_keywords, index)"
                    >{{ tag }}</ElTag
                  ></div
                ></div
              ><div class="tg-template__field"
                ><span>屏蔽词词库</span
                ><div class="tg-template__library-select"
                  ><ElSelect v-model="rules.keyword_library_id" clearable placeholder="选择屏蔽词库"
                    ><ElOption
                      v-for="library in keywordLibraries"
                      :key="library.id"
                      :label="library.name + '（' + library.keywords.length + ' 个词）'"
                      :value="library.id" /></ElSelect
                  ><BaseButton size="small" @click="openLibraryDialog"
                    >创建屏蔽词库</BaseButton
                  ></div
                ></div
              ><div class="tg-template__field tg-template__field--vertical"
                ><span>排除关键词（屏蔽词），输入后按回车添加</span
                ><ElInput
                  v-model="excludeKeywordDraft"
                  placeholder="输入排除词后按回车"
                  @keydown="handleExcludeKeydown"
                  ><template #suffix><span>Enter 添加</span></template></ElInput
                ><div class="tg-template__hint">未设置标题关键词时下载全部，命中屏蔽词会跳过</div
                ><div class="tg-template__tags"
                  ><ElTag
                    v-for="(tag, index) in rules.exclude_keywords"
                    :key="tag"
                    type="danger"
                    closable
                    @close="removeTag(rules.exclude_keywords, index)"
                    >{{ tag }}</ElTag
                  ></div
                ></div
              ><div class="tg-template__field"
                ><span>文件大小范围 MB</span
                ><div class="tg-template__inline-fields"
                  ><ElInputNumber v-model="rules.min_size_mb" :min="0" :max="102400" /><span
                    >至</span
                  ><ElInputNumber v-model="rules.max_size_mb" :min="0" :max="102400" /><span
                    >最大值填 0 表示不限</span
                  ></div
                ></div
              ><div class="tg-template__field"
                ><span>相册分组</span
                ><ElRadioGroup v-model="rules.group_mode"
                  ><ElRadio label="auto">自动分组（按 Telegram 相册）</ElRadio
                  ><ElRadio label="album">按 Telegram 相册</ElRadio
                  ><ElRadio label="message">按单条消息</ElRadio></ElRadioGroup
                ></div
              ><div class="tg-template__field"
                ><span>关键词匹配范围</span
                ><ElRadioGroup v-model="rules.keyword_scope"
                  ><ElRadio label="group">整组标题</ElRadio
                  ><ElRadio label="message">单条标题</ElRadio></ElRadioGroup
                ></div
              ><div class="tg-template__field"
                ><span>命中相册后下载整组</span
                ><ElSwitch v-model="rules.include_album_siblings" /></div
            ></ElTabPane>
            <ElTabPane label="文件处理" name="file"
              ><div class="tg-template__field"
                ><span>文件名</span
                ><ElRadioGroup v-model="rules.filename_mode"
                  ><ElRadio label="original">保留原文件名</ElRadio
                  ><ElRadio label="template">使用模板</ElRadio></ElRadioGroup
                ></div
              ><div v-if="rules.filename_mode === 'template'" class="tg-template__field"
                ><span>文件名模板</span
                ><ElInput
                  v-model="rules.filename_template"
                  placeholder="{date}_{index}_{original_filename}" /></div
              ><div class="tg-template__field"
                ><span>校验和</span
                ><ElSelect v-model="rules.checksum_mode"
                  ><ElOption label="不计算校验和" value="none" /><ElOption
                    label="计算 MD5"
                    value="md5" /><ElOption label="计算 SHA-256" value="sha256" /></ElSelect></div
              ><div class="tg-template__field"
                ><span>修改文件哈希</span><ElSwitch v-model="rules.checksum_rewrite" /><span
                  class="tg-template__hint"
                  >生成处理副本并修改副本内容，原文件保持不变</span
                ></div
              ><div class="tg-template__field"
                ><span>整组完成后删除本地文件</span
                ><ElSwitch
                  v-model="rules.cleanup_local_files"
                  :disabled="isForwardMode || rules.publish_mode === 'none'"
                /><span class="tg-template__hint"
                  >仅在主发布和预览均确认后清理，单独发布预览时保留原件。</span
                ></div
              ></ElTabPane
            >
            <ElTabPane label="标题与封面" name="caption"
              ><div class="tg-template__field"
                ><span>标题来源</span
                ><ElRadioGroup v-model="rules.caption_mode"
                  ><ElRadio label="original">保留原始标题</ElRadio
                  ><ElRadio label="template">使用标题模板</ElRadio></ElRadioGroup
                ></div
              ><div class="tg-template__field"
                ><span>标题模板</span
                ><ElInput
                  v-model="rules.caption_template"
                  type="textarea"
                  :rows="2"
                  placeholder="{original_caption}" /></div
              ><div class="tg-template__field tg-template__field--vertical"
                ><span>标题替换</span
                ><div
                  v-for="(replacement, index) in rules.caption_replacements"
                  :key="index"
                  class="tg-template__replacement"
                  ><ElInput v-model="replacement.from" placeholder="查找文字" /><ElInput
                    v-model="replacement.to"
                    placeholder="替换为"
                  /><BaseButton size="small" type="danger" @click="removeReplacement(index)"
                    >删除</BaseButton
                  ></div
                ><BaseButton size="small" @click="addReplacement">添加替换规则</BaseButton></div
              ><div class="tg-template__field"
                ><span>屏蔽标题中的链接</span><ElSwitch v-model="rules.block_links" /></div
              ><div class="tg-template__field"
                ><span>标题中的 # 标签</span
                ><ElSelect v-model="rules.hashtag_mode"
                  ><ElOption label="保留原样" value="preserve" /><ElOption
                    label="移除标签"
                    value="remove" /><ElOption label="仅保留标签" value="only" /><ElOption
                    label="规范化标签"
                    value="normalize" /></ElSelect></div
              ><ElDivider content-position="left">封面来源</ElDivider
              ><p class="tg-template__hint"
                >原始图片来自来源群组。选择视频截图时从视频生成图片。自动模式优先使用原始图片，没有原始图片时才截图。</p
              ><div class="tg-template__field"
                ><span>封面来源</span
                ><ElSelect v-model="rules.cover_source"
                  ><ElOption label="来源中的原始图片" value="original" /><ElOption
                    label="从视频截图"
                    value="video" /><ElOption
                    label="原始图片优先，缺少时视频截图"
                    value="auto" /><ElOption label="不生成封面" value="none" /></ElSelect></div
              ><div class="tg-template__field"
                ><span>封面画布比例</span
                ><ElSelect v-model="rules.cover_layout"
                  ><ElOption label="统一横屏 16:9（竖屏多帧拼图）" value="landscape" /><ElOption
                    label="统一方形 1:1（不裁剪，深色留边）"
                    value="square" /><ElOption
                    label="统一竖屏 9:16（不裁剪，深色留边）"
                    value="portrait" /><ElOption label="保持原始比例" value="original" /></ElSelect
                ><span class="tg-template__hint"
                  >横屏正常缩放；竖屏会从不同时间段取多帧横向拼成一张 16:9 封面，避免黑边。</span
                ></div
              ><div class="tg-template__field"
                ><span>封面数量</span
                ><ElInputNumber v-model="rules.cover_count" :min="1" :max="12" /></div
            ></ElTabPane>
            <ElTabPane label="发布规则" name="publish"
              ><div class="tg-template__preset-row"
                ><span>快速套用</span
                ><BaseButton size="small" @click="applyPreset('download')">只下载</BaseButton
                ><BaseButton size="small" @click="applyPreset('forward')">原样转发</BaseButton
                ><BaseButton size="small" type="primary" @click="applyPreset('publish')"
                  >封面＋回复视频</BaseButton
                ></div
              ><div class="tg-template__field"
                ><span>发布模式</span
                ><ElSelect v-model="rules.publish_mode"
                  ><ElOption label="只下载，不发布" value="none" /><ElOption
                    label="合并为相册发布"
                    value="album" /><ElOption
                    label="每个文件单独发布"
                    value="individual" /><ElOption
                    label="封面和标题，视频作为回复"
                    value="cover_reply" /><ElOption
                    label="标题文字，媒体作为回复"
                    value="text_reply" /><ElOption
                    label="原样转发（按原顺序）"
                    value="forward" /></ElSelect></div
              ><p v-if="isForwardMode" class="tg-template__hint"
                >按来源消息顺序直接转发，保留原消息内容和媒体，不重新编码、不改标题、不生成封面；需要使用已登录
                TG 账号。</p
              ><div class="tg-template__field"
                ><span>上传方式</span
                ><ElSelect v-model="rules.upload_mode" :disabled="isForwardMode"
                  ><ElOption label="使用已登录 TG 账号上传" value="account" /><ElOption
                    label="使用机器人 Bot API 上传"
                    value="bot" /></ElSelect></div
              ><div class="tg-template__field"
                ><span>视频发送方式</span
                ><ElRadioGroup v-model="rules.video_send_mode"
                  ><ElRadio label="video">视频</ElRadio
                  ><ElRadio label="document">文件</ElRadio></ElRadioGroup
                ></div
              ><div class="tg-template__field"
                ><span>图片发送方式</span
                ><ElRadioGroup v-model="rules.image_send_mode"
                  ><ElRadio label="photo">照片</ElRadio
                  ><ElRadio label="document">文件</ElRadio></ElRadioGroup
                ></div
              ><div v-if="rules.upload_mode === 'bot'" class="tg-template__field"
                ><span>Bot API 地址</span
                ><ElInput v-model="rules.bot_api_url" placeholder="https://api.telegram.org" /></div
              ><div class="tg-template__field"
                ><span>发送间隔（秒）</span
                ><ElInputNumber v-model="rules.send_interval_secs" :min="0" :max="3600" /></div
              ><div class="tg-template__field"
                ><span>下载失败重试次数</span
                ><ElInputNumber
                  v-model="rules.retry_limit"
                  :min="0"
                  :max="20"
                  :disabled="isForwardMode"
                />
                <span class="tg-template__hint"
                  >仅重试媒体下载时的临时网络或服务端错误。发布结果不明时请先核对目标群。</span
                ></div
              ><ElDivider content-position="left">视频预览</ElDivider
              ><p class="tg-template__hint"
                >有主发布时，先发布原媒体，再向预览目标发送短视频和回复图片。仅下载模式也可单独发布预览。原样转发不下载原件，无法生成预览。</p
              ><div class="tg-template__field"
                ><span>上传视频预览</span
                ><ElSwitch v-model="rules.preview_enabled" :disabled="isForwardMode" /></div
              ><template v-if="rules.preview_enabled"
                ><div class="tg-template__field"
                  ><span>预览视频时长（秒）</span
                  ><ElInputNumber
                    v-model="rules.preview_duration_secs"
                    :min="1"
                    :max="3600"
                    controls-position="right" /></div
                ><div class="tg-template__field"
                  ><span>预览取帧方式</span
                  ><ElRadioGroup v-model="rules.frame_mode"
                    ><ElRadio label="count">按数量均匀分段</ElRadio
                    ><ElRadio label="interval">按固定间隔</ElRadio></ElRadioGroup
                  ></div
                ><div v-if="rules.frame_mode === 'count'" class="tg-template__field"
                  ><span>预览取帧数量</span
                  ><ElInputNumber
                    v-model="rules.preview_frame_count"
                    :min="1"
                    :max="12"
                    controls-position="right"
                  /><span class="tg-template__hint"
                    >例如 9 分钟视频取 9 帧，会按时间均匀分段抽取。</span
                  ></div
                ><div v-else class="tg-template__field"
                  ><span>取帧间隔（秒）</span
                  ><ElInputNumber
                    v-model="rules.frame_interval_secs"
                    :min="1"
                    :max="3600"
                    controls-position="right"
                  /><span class="tg-template__hint">例如设置 60，表示每 60 秒取一帧。</span></div
                ><div class="tg-template__field"
                  ><span>{{ rules.upload_mode === 'bot' ? '查询群组的账号' : '发送账号' }}</span
                  ><ElSelect
                    v-model="rules.preview_account_id"
                    placeholder="选择已登录 TG 账号"
                    @change="handlePreviewAccountChange"
                    ><ElOption
                      v-for="account in tgAccounts"
                      :key="account.id"
                      :label="account.name"
                      :value="account.id" /></ElSelect></div
                ><div class="tg-template__field"
                  ><span>发送群组或频道</span
                  ><ElSelect
                    v-model="previewTargetKey"
                    :loading="previewGroupsLoading"
                    placeholder="先选择发送账号"
                    ><ElOption
                      v-for="group in previewGroups"
                      :key="group.peer_id + ':' + group.chat_type"
                      :label="group.title || group.username || group.peer_id"
                      :value="group.peer_id + ':' + group.chat_type" /></ElSelect
                  ><span class="tg-template__hint">{{
                    rules.upload_mode === 'bot'
                      ? '使用任务选择的机器人发送，请确认机器人在预览目标有发言权限。'
                      : '列表来自所选发送账号已加入的群组和频道。'
                  }}</span></div
                ><div class="tg-template__field"
                  ><span>预览文案</span
                  ><ElSelect v-model="rules.preview_caption_mode"
                    ><ElOption label="保留原始文案" value="original" /><ElOption
                      label="不附带文案"
                      value="none" /></ElSelect></div
                ><div class="tg-template__field"
                  ><span>预览发送间隔（秒）</span
                  ><ElInputNumber
                    v-model="rules.preview_send_interval_secs"
                    :min="1"
                    :max="3600"
                    controls-position="right" /></div></template
            ></ElTabPane> </ElTabs></div
      ></div>
      <template #footer
        ><BaseButton @click="dialogVisible = false">取消</BaseButton
        ><BaseButton
          type="primary"
          :loading="saving"
          :disabled="!form.name.trim()"
          @click="saveTemplate"
          >保存模板</BaseButton
        ></template
      >
    </ElDialog>
    <ElDialog v-model="libraryDialogVisible" title="创建屏蔽词库" width="520px" destroy-on-close>
      <div class="tg-template__field">
        <span>屏蔽词库名称</span>
        <ElInput v-model="libraryForm.name" maxlength="80" placeholder="例如：视频屏蔽词" />
      </div>
      <div class="tg-template__field tg-template__field--vertical">
        <span>屏蔽词，输入后按回车添加</span>
        <ElInput
          v-model="libraryKeywordDraft"
          placeholder="输入关键词后按回车"
          @keydown="handleLibraryKeywordKeydown"
        />
        <div class="tg-template__tags">
          <ElTag
            v-for="(keyword, index) in libraryForm.keywords"
            :key="keyword"
            closable
            @close="libraryForm.keywords.splice(index, 1)"
            >{{ keyword }}</ElTag
          >
        </div>
      </div>
      <template #footer>
        <BaseButton @click="libraryDialogVisible = false">取消</BaseButton>
        <BaseButton
          type="primary"
          :loading="librarySaving"
          :disabled="
            !libraryForm.name.trim() ||
            (!libraryForm.keywords.length && !libraryKeywordDraft.trim())
          "
          @click="saveLibrary"
          >保存词库</BaseButton
        >
      </template>
    </ElDialog>
  </ContentWrap>
</template>

<style lang="less">
.tg-template__toolbar,
.tg-template__actions,
.tg-template__preset-row,
.tg-template__inline-fields,
.tg-template__replacement {
  display: flex;
  align-items: center;
  gap: 8px;
}
.tg-template__toolbar {
  margin-bottom: 14px;
}
.tg-template__actions {
  flex-wrap: wrap;
}
.tg-template__muted,
.tg-template__hint {
  color: var(--el-text-color-secondary);
  font-size: 12px;
}
.tg-template__editor {
  display: block;
}
.tg-template__identity {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
  margin-bottom: 14px;
}
.tg-template__field {
  display: grid;
  grid-template-columns: 150px minmax(0, 1fr);
  align-items: center;
  gap: 12px;
  margin-bottom: 16px;
}
.tg-template__field > span {
  color: var(--el-text-color-regular);
}
.tg-template__field--vertical {
  grid-template-columns: 1fr;
  align-items: start;
}
.tg-template__inline-fields span {
  white-space: nowrap;
}
.tg-template__replacement {
  margin-bottom: 8px;
}
.tg-template__replacement .el-input {
  flex: 1;
}
.tg-template__tags {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 8px;
}
.tg-template__library-select {
  display: flex;
  align-items: center;
  gap: 8px;
}
.tg-template__library-select .el-select {
  flex: 1;
}
@media (max-width: 900px) {
  .tg-template__editor {
    grid-template-columns: 1fr;
  }
  .tg-template__identity {
    grid-template-columns: 1fr;
  }
}
</style>
