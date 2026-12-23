<script setup lang="tsx">
import { onBeforeUnmount, reactive, ref, unref, watch } from 'vue'
import { GetTgAccountList, AddTgAccount, EditTgAccount, DelTgAccount } from '@/api/tgaccount'
import type { TgAccountType } from '@/api/tgaccount'
import { GetTgProfile } from '@/api/tglogin'
import type { TgProfile } from '@/api/tglogin'
import { useTable } from '@/hooks/web/useTable'
import { Table, TableColumn } from '@/components/Table'
import { Search } from '@/components/Search'
import { FormSchema } from '@/components/Form'
import { ContentWrap } from '@/components/ContentWrap'
import { Dialog } from '@/components/Dialog'
import { BaseButton } from '@/components/Button'
import { ElTag, ElMessageBox, ElMessage, ElAvatar } from 'element-plus'
import Write from './components/Write.vue'
import LoginDialog from './components/LoginDialog.vue'
import GroupsDialog from './components/GroupsDialog.vue'

let active = true
let listGeneration = 0

const { tableRegister, tableState, tableMethods } = useTable({
  fetchDataApi: async () => {
    const generation = ++listGeneration
    const res = await GetTgAccountList({
      page_num: unref(page_num),
      page_size: unref(page_size),
      ...unref(searchParams),
      account_type: 'tg'
    })
    if (!active || generation !== listGeneration) throw new Error('Discarded stale account list')
    return {
      list: res.data.list || [],
      total: res.data.total
    }
  }
})

const { dataList, loading, total, page_size, page_num } = tableState
const { getList } = tableMethods

const profiles = ref<Record<string, TgProfile>>({})
const pendingProfiles = new Set<string>()
let profileGeneration = 0
const creatingAccount = ref(false)

const loadProfile = async (row: TgAccountType) => {
  if (row.account_type !== 'tg' || row.status !== '0' || pendingProfiles.has(row.id)) return
  pendingProfiles.add(row.id)
  const generation = profileGeneration
  try {
    const res = await GetTgProfile({ id: row.id })
    if (generation === profileGeneration && res?.data) profiles.value[row.id] = res.data
  } catch {
    // Accounts without a valid active session keep the initial fallback.
  } finally {
    pendingProfiles.delete(row.id)
  }
}

watch(
  dataList,
  (rows) => {
    for (const row of rows as TgAccountType[]) void loadProfile(row)
  },
  { immediate: true }
)

onBeforeUnmount(() => {
  active = false
  listGeneration++
  profileGeneration++
})

const tableColumns = reactive<TableColumn[]>([
  {
    field: 'index',
    label: '序号',
    width: 100,
    slots: {
      default: (data: any) => {
        const row = data.row as TgAccountType
        const profile = profiles.value[row.id]
        return (
          <div class="flex items-center gap-8px">
            <span>{data.$index + 1}</span>
            <ElAvatar size={32} src={profile?.avatar_data_url || undefined}>
              {(row.name || '?').slice(0, 1)}
            </ElAvatar>
          </div>
        )
      }
    }
  },
  {
    field: 'name',
    label: '账号名称',
    slots: {
      default: (data: any) => {
        const row = data.row as TgAccountType
        return <span class="font-600 truncate">{row.name}</span>
      }
    }
  },
  {
    field: 'phone',
    label: '手机号',
    slots: {
      default: (data: any) => <span>{data.row.phone || '—'}</span>
    }
  },
  {
    field: 'status',
    label: '状态',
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
    slots: {
      default: (data: any) => <span>{data.row.last_login_at || '未登录'}</span>
    }
  },
  {
    field: 'remark',
    label: '备注',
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
            <BaseButton type="success" size="small" class="ml-8px" onClick={() => openLogin(row)}>
              登录
            </BaseButton>
            <BaseButton size="small" class="ml-8px" onClick={() => openGroups(row)}>
              查看群组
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
    label: '账号名称',
    component: 'Input'
  }
])

const searchParams = ref({})
const setSearchParams = (data: any) => {
  searchParams.value = data
  getList()
}

/** 登录弹窗 */
const loginRef = ref<any>()
const groupsRef = ref<any>()
const openGroups = (row: any) => {
  groupsRef.value?.open(row.id, row.name)
}
const openLogin = (row: any) => {
  loginRef.value?.open(row.id, row.name)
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
  dialogTitle.value = type === 'edit' ? '编辑 TG 账号' : '新增 TG 账号'
  actionType.value = type
  currentRow.value = row
  dialogVisible.value = true
}

const addAction = async () => {
  if (creatingAccount.value) return
  // 直接创建空 TG 账号记录并进入账号登录；账号名稍后可编辑。
  creatingAccount.value = true
  try {
    const name = '新TG账号 ' + Date.now()
    const res = await AddTgAccount({
      account_type: 'tg',
      name,
      api_id: 0,
      api_hash: '',
      bot_token: '',
      phone: '',
      status: '0',
      remark: ''
    })
    if (!active) return
    const matched = String(res?.data || '').match(/id:\s*(\d+)\s*$/)
    if (!matched) {
      ElMessage.error('账号已创建，但未能读取账号编号，请刷新后从列表登录')
      await getList()
      return
    }
    await getList()
    if (active) loginRef.value?.open(matched[1], name)
  } catch (error: any) {
    if (active) ElMessage.error(error?.response?.data?.message || error?.message || '新增账号失败')
  } finally {
    creatingAccount.value = false
  }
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
      if (id) delete profiles.value[id]
    } else {
      const res = await AddTgAccount(formData)
      if (!active) return
      ElMessage.success('新增成功')
      const matched = String(res?.data || '').match(/id:\s*(\d+)\s*$/)
      if (!matched) ElMessage.warning('账号已创建，请从列表中选择账号完成登录')
      else if (isCurrent()) loginRef.value?.open(matched[1], formData.name)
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
  <ContentWrap>
    <Search :schema="searchSchema" @reset="setSearchParams" @search="setSearchParams" />
    <div class="mb-10px">
      <BaseButton type="primary" :loading="creatingAccount" @click="addAction()"
        >新增账号</BaseButton
      >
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
    <LoginDialog ref="loginRef" @success="getList()" />
    <GroupsDialog ref="groupsRef" />
    <Dialog v-model="dialogVisible" :title="dialogTitle" max-height="600px">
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
  </ContentWrap>
</template>
