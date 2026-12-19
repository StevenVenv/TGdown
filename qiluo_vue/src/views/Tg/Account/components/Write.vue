<script setup lang="tsx">
import { Form, FormSchema } from '@/components/Form'
import { useForm } from '@/hooks/web/useForm'
import { PropType, computed, ref, watch } from 'vue'
import { useValidator } from '@/hooks/web/useValidator'
import { ElAlert, ElRadio, ElRadioGroup } from 'element-plus'

const { required } = useValidator()

const props = defineProps({
  currentRow: {
    type: Object as PropType<any>,
    default: () => null
  },
  actionType: {
    type: String as PropType<'add' | 'edit'>,
    default: 'add'
  }
})

/** 当前表单中的账号类型，用于动态决定哪些字段必填 */
const currentType = ref<string>('tg')

/**
 * 按账号类型决定必填项：
 * - tg（读取下载）：手机号、API ID、API Hash 必填
 * - bot（上传）：Bot Token 必填
 */
const rules = computed(() => {
  const base: Record<string, any> = {
    account_type: [required()],
    name: [required()]
  }
  if (currentType.value === 'bot') {
    base.bot_token = [required()]
  } else {
    base.phone = [required()]
    base.api_hash = [required()]
  }
  return base
})

const formSchema = ref<FormSchema[]>([
  {
    field: 'account_type',
    label: '账号类型',
    component: 'RadioGroup',
    value: 'tg',
    colProps: { span: 24 },
    componentProps: {
      options: [
        { label: 'TG 账号（读取下载）', value: 'tg' },
        { label: '机器人（上传）', value: 'bot' }
      ]
    },
    formItemProps: {
      slots: {
        default: (formData) => {
          return (
            <div class="w-[100%]">
              <ElRadioGroup
                v-model={formData.account_type}
                onChange={(v: any) => (currentType.value = v)}
              >
                <ElRadio value="tg">TG 账号（读取下载）</ElRadio>
                <ElRadio value="bot">机器人（上传）</ElRadio>
              </ElRadioGroup>
              <ElAlert
                type="info"
                show-icon={false}
                class="mt-8px"
                title={
                  formData.account_type === 'bot'
                    ? '机器人账号用于「上传」：把下载好的媒体文件发送到指定频道或群组。'
                    : 'TG 账号用于「读取与下载」：登录个人账号后可读取已加入的频道/群组并下载媒体。'
                }
              />
            </div>
          )
        }
      }
    }
  },
  {
    field: 'name',
    label: '账号名称',
    component: 'Input',
    componentProps: {
      placeholder: '便于区分的备注名，如：我的主号、上传机器人'
    }
  },
  {
    field: 'phone',
    label: '手机号',
    component: 'Input',
    componentProps: {
      placeholder: '国际格式，如 +8613800138000'
    }
  },
  {
    field: 'api_id',
    label: 'API ID',
    component: 'InputNumber',
    componentProps: {
      min: 0,
      controlsPosition: 'right',
      class: 'w-[100%]'
    }
  },
  {
    field: 'api_hash',
    label: 'API Hash',
    component: 'Input',
    componentProps: {
      placeholder: '在 my.telegram.org 申请',
      showPassword: true
    }
  },
  {
    field: 'bot_token',
    label: 'Bot Token',
    component: 'Input',
    componentProps: {
      placeholder: '由 @BotFather 下发，形如 123456:ABC-DEF',
      showPassword: true
    }
  },
  {
    field: 'status',
    label: '状态',
    component: 'Select',
    componentProps: {
      options: [
        { label: '正常', value: '0' },
        { label: '停用', value: '1' }
      ]
    }
  },
  {
    field: 'remark',
    label: '备注',
    component: 'Input',
    componentProps: {
      type: 'textarea',
      rows: 2,
      placeholder: '选填'
    },
    colProps: { span: 24 }
  }
])

const { formRegister, formMethods } = useForm()
const { setValues, getFormData, getElFormExpose } = formMethods

const submit = async () => {
  const elForm = await getElFormExpose()
  const valid = await elForm?.validate().catch((err) => {
    console.log(err)
  })
  if (valid) {
    const formData = await getFormData()
    return formData
  }
}

watch(
  () => props.currentRow,
  (currentRow) => {
    if (!currentRow) return
    currentType.value = currentRow.account_type || 'tg'
    setValues(currentRow)
  },
  { deep: true, immediate: true }
)

defineExpose({
  submit
})
</script>

<template>
  <Form :rules="rules" @register="formRegister" :schema="formSchema" />
</template>
