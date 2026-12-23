import { useI18n } from '@/hooks/web/useI18n'
import { Table, TableExpose, TableProps, TableSetProps, TableColumn } from '@/components/Table'
import { ElTable, ElMessageBox, ElMessage } from 'element-plus'
import { ref, watch, unref, nextTick, onMounted, onBeforeUnmount } from 'vue'
import { getRequestErrorMessage } from '@/utils/requestError'

const { t } = useI18n()

interface UseTableConfig {
  /**
   * 是否初始化的时候请求一次
   */
  immediate?: boolean
  fetchDataApi: () => Promise<{
    list: any[]
    total?: number
  }>
  fetchDelApi?: () => Promise<boolean>
}

export const useTable = (config: UseTableConfig) => {
  const { immediate = true } = config

  const loading = ref(false)
  const loadError = ref('')
  const page_num = ref(1)
  const page_size = ref(10)
  const total = ref(0)
  const dataList = ref<any[]>([])
  let active = true
  let requestGeneration = 0
  let deleting = false

  watch([page_num, page_size], ([page, size], [, previousSize]) => {
    if (size !== previousSize && page !== 1) {
      page_num.value = 1
      return
    }
    void methods.getList()
  })

  onBeforeUnmount(() => {
    active = false
    requestGeneration++
  })

  onMounted(() => {
    if (immediate) {
      methods.getList()
    }
  })

  // Table实例
  const tableRef = ref<typeof Table & TableExpose>()

  // ElTable实例
  const elTableRef = ref<ComponentRef<typeof ElTable>>()

  const register = (ref: typeof Table & TableExpose, elRef: ComponentRef<typeof ElTable>) => {
    tableRef.value = ref
    elTableRef.value = unref(elRef)
  }

  const getTable = async () => {
    await nextTick()
    const table = unref(tableRef)
    if (!table) {
      console.error('The table is not registered. Please use the register method to register')
    }
    return table
  }

  const methods = {
    /**
     * 获取表单数据
     */
    getList: async () => {
      if (!active) return
      const generation = ++requestGeneration
      loading.value = true
      try {
        const res = await config?.fetchDataApi()
        if (!active || generation !== requestGeneration) return
        if (res) {
          dataList.value = res.list
          total.value = res.total || 0
          loadError.value = ''
        }
      } catch (err) {
        if (active && generation === requestGeneration) {
          loadError.value = getRequestErrorMessage(err, '加载数据失败，请重试')
        }
      } finally {
        if (active && generation === requestGeneration) loading.value = false
      }
    },

    /**
     * @description 设置table组件的props
     * @param props table组件的props
     */
    setProps: async (props: TableProps = {}) => {
      const table = await getTable()
      table?.setProps(props)
    },

    /**
     * @description 设置column
     * @param columnProps 需要设置的列
     */
    setColumn: async (columnProps: TableSetProps[]) => {
      const table = await getTable()
      table?.setColumn(columnProps)
    },

    /**
     * @description 新增column
     * @param tableColumn 需要新增数据
     * @param index 在哪里新增
     */
    addColumn: async (tableColumn: TableColumn, index?: number) => {
      const table = await getTable()
      table?.addColumn(tableColumn, index)
    },

    /**
     * @description 删除column
     * @param field 删除哪个数据
     */
    delColumn: async (field: string) => {
      const table = await getTable()
      table?.delColumn(field)
    },

    /**
     * @description 获取ElTable组件的实例
     * @returns ElTable instance
     */
    getElTableExpose: async () => {
      await getTable()
      return unref(elTableRef)
    },

    refresh: () => {
      methods.getList()
    },

    // sortableChange: (e: any) => {
    //   console.log('sortableChange', e)
    //   const { oldIndex, newIndex } = e
    //   dataList.value.splice(newIndex, 0, dataList.value.splice(oldIndex, 1)[0])
    //   // to do something
    // }
    // 删除数据
    delList: async (idsLength: number) => {
      const { fetchDelApi } = config
      if (!fetchDelApi || !active || deleting) return
      deleting = true
      try {
        try {
          await ElMessageBox.confirm(t('common.delMessage'), t('common.delWarning'), {
            confirmButtonText: t('common.delOk'),
            cancelButtonText: t('common.delCancel'),
            type: 'warning'
          })
        } catch {
          return
        }
        if (!active) return
        const res = await fetchDelApi()
        if (!active || !res) return
        ElMessage.success(t('common.delSuccess'))
        const remaining = Math.max(0, total.value - idsLength)
        const lastPage = Math.max(1, Math.ceil(remaining / page_size.value))
        const current = Math.min(page_num.value, lastPage)
        if (page_num.value === current) await methods.getList()
        else page_num.value = current
      } catch (error) {
        if (active) ElMessage.error(getRequestErrorMessage(error, '删除失败，请重试'))
      } finally {
        deleting = false
      }
    }
  }

  return {
    tableRegister: register,
    tableMethods: methods,
    tableState: {
      page_num,
      page_size,
      total,
      dataList,
      loading,
      loadError
    }
  }
}
