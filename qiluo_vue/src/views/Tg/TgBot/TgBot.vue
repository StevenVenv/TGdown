<script setup lang="tsx">
import { onBeforeUnmount, reactive, ref, unref, watch } from 'vue'
import {
  GetTgAccountList,
  AddTgAccount,
  EditTgAccount,
  DelTgAccount,
  CheckTgAccount,
  RefreshTgAccountStatus
} from '@/api/tgaccount'
import type { TgAccountType } from '@/api/tgaccount'
import { useTable } from '@/hooks/web/useTable'
import { Table, TableColumn } from '@/components/Table'
import { Search } from '@/components/Search'
import { FormSchema } from '@/components/Form'
import TgPage from '@/views/Tg/components/TgPage.vue'
import { Dialog } from '@/components/Dialog'
import { BaseButton } from '@/components/Button'
import { ElAvatar, ElTag, ElAlert, ElMessageBox, ElMessage } from 'element-plus'
import { GetTgBotAvatar } from '@/api/tgbotchat'
import Write from './components/Write.vue'
import BotChats from './components/BotChats.vue'

let active = true
let listGeneration = 0

const { tableRegister, tableState, tableMethods } = useTable({
  fetchDataApi: async () => {
    const generation = ++listGeneration
    const res = await GetTgAccountList({
      page_num: unref(page_num),
      page_size: unref(page_size),
      ...unref(searchParams),
      account_type: 'bot'
    })
    if (!active || generation !== listGeneration) throw new Error('Discarded stale account list')
    return {
      list: res.data.list || [],
      total: res.data.total
    }
  }
})

const { dataList, loading, loadError, total, page_size, page_num } = tableState
const { getList } = tableMethods

const avatars = ref<Record<string, string>>({})
const pendingAvatars = new Set<string>()
const avatarErrors = new Set<string>()
let avatarGeneration = 0
const loadBotAvatar = async (row: TgAccountType) => {
  if (
    row.account_type !== 'bot' ||
    pendingAvatars.has(row.id) ||
    avatars.value[row.id] ||
    avatarErrors.has(row.id)
  )
    return
  pendingAvatars.add(row.id)
  const generation = avatarGeneration
  try {
    const res = await GetTgBotAvatar({ id: row.id })
    if (generation === avatarGeneration && res?.data) avatars.value[row.id] = res.data
  } catch {
    // Bots without a public photo keep their initial fallback.
    if (generation === avatarGeneration) avatarErrors.add(row.id)
  } finally {
    pendingAvatars.delete(row.id)
  }
}

watch(
  dataList,
  (rows) => {
    for (const row of rows as TgAccountType[]) void loadBotAvatar(row)
  },
  { immediate: true }
)

onBeforeUnmount(() => {
  active = false
  listGeneration++
  avatarGeneration++
})

const tableColumns = reactive<TableColumn[]>([
  { field: 'index', label: '序号', type: 'index', width: 60 },
  {
    field: 'name',
    label: '机器人名称',
    minWidth: 180,
    slots: {
      default: (data: any) => (
        <div class="tg-bot__identity">
          <ElAvatar class="tg-bot__avatar" size={32} src={avatars.value[data.row.id]}>
            {(data.row.name || '?').slice(0, 1)}
          </ElAvatar>
          <span class="tg-bot__name" title={data.row.name}>
            {data.row.name}
          </span>
        </div>
      )
    }
  },
  {
    field: 'bot_token',
    label: 'Bot Token',
    minWidth: 150,
    slots: {
      default: (data: any) => <span class="font-mono text-12px">{data.row.bot_token || '—'}</span>
    }
  },
  {
    field: 'status',
    label: '状态',
    width: 80,
    slots: {
      default: (data: any) =>
        data.row.status === '0' ? (
          <ElTag type="success">正常</ElTag>
        ) : data.row.status === '2' ? (
          <ElTag type="warning">待核验</ElTag>
        ) : (
          <ElTag type="danger">停用</ElTag>
        )
    }
  },
  {
    field: 'last_login_at',
    label: '最近登录',
    minWidth: 170,
    slots: {
      default: (data: any) => <span>{data.row.last_login_at || '未登录'}</span>
    }
  },
  {
    field: 'remark',
    label: '备注',
    minWidth: 180,
    slots: {
      default: (data: any) => <span>{data.row.remark || '—'}</span>
    }
  },
  {
    field: 'action',
    label: '操作',
    width: 290,
    fixed: 'right',
    slots: {
      default: (data: any) => {
        const row = data.row as TgAccountType
        return (
          <>
            <BaseButton type="primary" size="small" onClick={() => action(row, 'edit')}>
              编辑
            </BaseButton>
            <BaseButton type="success" size="small" class="ml-8px" onClick={() => openChats(row)}>
              查看会话
            </BaseButton>
            <BaseButton
              size="small"
              class="ml-8px"
              loading={checkingId.value === row.id}
              onClick={() => checkRow(row)}
            >
              检测
            </BaseButton>
            <BaseButton
              type="danger"
              size="small"
              class="ml-8px"
              loading={deletingIds.has(row.id)}
              onClick={() => delAction(row)}
            >
              删除
            </BaseButton>
          </>
        )
      }
    }
  }
])

const searchSchema = reactive<FormSchema[]>([
  {
    field: 'name',
    label: '机器人名称',
    component: 'Input'
  }
])

const searchParams = ref({})
const setSearchParams = (data: any) => {
  searchParams.value = data
  if (page_num.value === 1) void getList()
  else page_num.value = 1
}

/** 批量检测 */
const refreshLoading = ref(false)
const refreshAll = async () => {
  if (refreshLoading.value || checkingId.value) return
  refreshLoading.value = true
  try {
    const res = await RefreshTgAccountStatus()
    if (res && active) {
      ElMessage.success(res.data.message || '检测完成')
      await getList()
    }
  } catch (error: any) {
    if (active) ElMessage.error(error?.response?.data?.message || error?.message || '批量检测失败')
  } finally {
    refreshLoading.value = false
  }
}

/** 单行检测状态 */
const checkingId = ref('')
const checkRow = async (row: any) => {
  if (checkingId.value || refreshLoading.value) return
  checkingId.value = row.id
  try {
    const res = await CheckTgAccount({ id: row.id })
    if (res && active) {
      if (res.data.status === '0') {
        ElMessage.success(res.data.message || '连接正常')
      } else {
        ElMessage.warning(res.data.message || '检测异常')
      }
      await getList()
    }
  } catch (error: any) {
    if (active) ElMessage.error(error?.response?.data?.message || error?.message || '检测失败')
  } finally {
    checkingId.value = ''
  }
}

/** 会话弹窗 */
const chatsRef = ref<any>()
const openChats = (row: any) => {
  chatsRef.value?.open(row.id, row.name)
}

const dialogVisible = ref(false)
const dialogTitle = ref('')
const actionType = ref<'add' | 'edit'>('add')
const currentRow = ref<Partial<TgAccountType>>({})
const writeRef = ref<any>()
const saveLoading = ref(false)
let dialogGeneration = 0
watch(dialogVisible, () => dialogGeneration++, { flush: 'sync' })

/** 打开新增/编辑弹窗 */
const action = (row: Partial<TgAccountType>, type: 'add' | 'edit') => {
  if (saveLoading.value) return
  dialogGeneration++
  dialogTitle.value = type === 'edit' ? '编辑机器人' : '新增机器人'
  actionType.value = type
  currentRow.value = row
  dialogVisible.value = true
}

const addAction = () => {
  action(
    {
      account_type: 'bot',
      name: '',
      api_id: 0,
      api_hash: '',
      bot_token: '',
      phone: '',
      status: '0',
      remark: ''
    },
    'add'
  )
}

const save = async () => {
  if (saveLoading.value || !dialogVisible.value) return
  const generation = dialogGeneration
  const type = actionType.value
  const id = currentRow.value.id
  const isCurrent = () => active && generation === dialogGeneration
  saveLoading.value = true
  try {
    const formData = await unref(writeRef)?.submit()
    if (!formData || !isCurrent()) return
    if (type === 'edit') {
      await EditTgAccount({ ...formData, id: id as string })
      if (!active) return
      ElMessage.success('修改成功')
      if (id) {
        delete avatars.value[id]
        avatarErrors.delete(id)
      }
    } else {
      await AddTgAccount(formData)
      if (!active) return
      ElMessage.success('新增成功')
    }
    if (isCurrent()) dialogVisible.value = false
    await getList()
  } catch (error: any) {
    if (active) ElMessage.error(error?.response?.data?.message || error?.message || '保存失败')
  } finally {
    saveLoading.value = false
  }
}

const deletingIds = reactive(new Set<string>())
const delAction = async (row: TgAccountType) => {
  if (deletingIds.has(row.id)) return
  deletingIds.add(row.id)
  try {
    try {
      await ElMessageBox.confirm('确认删除该账号吗？删除后不可恢复。', '删除账号', {
        confirmButtonText: '确定',
        cancelButtonText: '取消',
        type: 'warning'
      })
    } catch {
      return
    }
    if (!active) return
    await DelTgAccount({ id: row.id })
    if (!active) return
    ElMessage.success('删除成功')
    await getList()
  } catch (error: any) {
    if (active) ElMessage.error(error?.response?.data?.message || error?.message || '删除失败')
  } finally {
    deletingIds.delete(row.id)
  }
}
</script>

<template>
  <TgPage
    title="TG 机器人"
    description="配置用于上传的机器人，管理目标会话，并检测连接状态。"
    icon="vi-ep:chat-dot-round"
  >
    <template #actions>
      <BaseButton :loading="refreshLoading" :disabled="!!checkingId" @click="refreshAll">
        批量检测状态
      </BaseButton>
      <BaseButton type="primary" @click="addAction()">新增机器人</BaseButton>
    </template>
    <Search
      :schema="searchSchema"
      :search-loading="loading"
      :reset-loading="loading"
      @reset="setSearchParams"
      @search="setSearchParams"
    />
    <ElAlert
      v-if="loadError"
      :title="loadError"
      :description="
        dataList.length ? '当前显示上次成功加载的数据，请重试获取最新结果。' : undefined
      "
      type="error"
      show-icon
      :closable="false"
      class="mb-16px"
    >
      <BaseButton :loading="loading" size="small" @click="getList">重新加载</BaseButton>
    </ElAlert>
    <Table
      v-if="!loadError || dataList.length"
      v-model:page-size="page_size"
      v-model:current-page="page_num"
      empty-text="暂无机器人，可新增机器人或调整筛选条件"
      :columns="tableColumns"
      :data="dataList"
      :loading="loading"
      :pagination="{ total, pagerCount: 5 }"
      @register="tableRegister"
    />
    <BotChats ref="chatsRef" />
    <Dialog
      v-model="dialogVisible"
      :title="dialogTitle"
      width="min(480px, calc(100vw - 32px))"
      max-height="calc(100dvh - 200px)"
      fit-content
    >
      <Write
        v-if="dialogVisible"
        ref="writeRef"
        :key="[actionType, currentRow.id || 'new'].join(':')"
        :current-row="currentRow"
        :action-type="actionType"
      />
      <template #footer>
        <BaseButton :disabled="saveLoading" @click="dialogVisible = false">取消</BaseButton>
        <BaseButton type="primary" :loading="saveLoading" @click="save">确定</BaseButton>
      </template>
    </Dialog>
  </TgPage>
</template>

<style lang="less">
.tg-bot__identity {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.tg-bot__avatar {
  flex: 0 0 32px;
}

.tg-bot__name {
  overflow: hidden;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
