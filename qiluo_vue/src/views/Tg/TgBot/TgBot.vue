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
import { ContentWrap } from '@/components/ContentWrap'
import { Dialog } from '@/components/Dialog'
import { BaseButton } from '@/components/Button'
import { ElAvatar, ElTag, ElMessageBox, ElMessage } from 'element-plus'
import { GetTgBotAvatar } from '@/api/tgbotchat'
import Write from './components/Write.vue'
import BotChats from './components/BotChats.vue'

const { tableRegister, tableState, tableMethods } = useTable({
  fetchDataApi: async () => {
    const res = await GetTgAccountList({
      page_num: unref(page_num),
      page_size: unref(page_size),
      ...unref(searchParams),
      account_type: 'bot'
    })
    return {
      list: res.data.list || [],
      total: res.data.total
    }
  }
})

const { dataList, loading, total, page_size, page_num } = tableState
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
    width: 380,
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
            <BaseButton type="danger" size="small" class="ml-8px" onClick={() => delAction(row)}>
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
  getList()
}

/** 批量检测 */
const refreshLoading = ref(false)
const refreshAll = async () => {
  refreshLoading.value = true
  try {
    const res = await RefreshTgAccountStatus()
    if (res) {
      ElMessage.success(res.data.message || '检测完成')
      getList()
    }
  } finally {
    refreshLoading.value = false
  }
}

/** 单行检测状态 */
const checkingId = ref('')
const checkRow = async (row: any) => {
  checkingId.value = row.id
  try {
    const res = await CheckTgAccount({ id: row.id })
    if (res) {
      if (res.data.status === '0') {
        ElMessage.success(res.data.message || '连接正常')
      } else {
        ElMessage.warning(res.data.message || '检测异常')
      }
      getList()
    }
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

/** 打开新增/编辑弹窗 */
const action = (row: Partial<TgAccountType>, type: 'add' | 'edit') => {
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
  const write = unref(writeRef)
  const formData = await write?.submit()
  if (!formData) return

  saveLoading.value = true
  try {
    if (actionType.value === 'edit') {
      await EditTgAccount(formData)
      ElMessage.success('修改成功')
      if (formData.id) {
        delete avatars.value[formData.id]
        avatarErrors.delete(formData.id)
      }
    } else {
      await AddTgAccount(formData)
      ElMessage.success('新增成功')
    }
    dialogVisible.value = false
    getList()
  } finally {
    saveLoading.value = false
  }
}

const delAction = (row: TgAccountType) => {
  ElMessageBox.confirm('确认删除该账号吗？删除后不可恢复。', '删除账号', {
    confirmButtonText: '确定',
    cancelButtonText: '取消',
    type: 'warning'
  })
    .then(async () => {
      await DelTgAccount({ id: row.id })
      ElMessage.success('删除成功')
      getList()
    })
    .catch(() => {
      ElMessage({ type: 'info', message: '已取消' })
    })
}
</script>

<template>
  <ContentWrap>
    <Search :schema="searchSchema" @reset="setSearchParams" @search="setSearchParams" />
    <div class="mb-10px">
      <BaseButton type="primary" @click="addAction()">新增账号</BaseButton>
      <BaseButton class="ml-8px" :loading="refreshLoading" @click="refreshAll">
        批量检测状态
      </BaseButton>
    </div>
    <Table
      v-model:page-size="page_size"
      v-model:current-page="page_num"
      :columns="tableColumns"
      :data="dataList"
      :loading="loading"
      :pagination="{ total }"
      @register="tableRegister"
    />
    <BotChats ref="chatsRef" />
    <Dialog v-model="dialogVisible" :title="dialogTitle" max-height="600px">
      <Write ref="writeRef" :current-row="currentRow" :action-type="actionType" />
      <template #footer>
        <BaseButton @click="dialogVisible = false">取消</BaseButton>
        <BaseButton type="primary" :loading="saveLoading" @click="save">确定</BaseButton>
      </template>
    </Dialog>
  </ContentWrap>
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
