<script setup lang="tsx">
import { Form, FormSchema } from '@/components/Form'
import { useForm } from '@/hooks/web/useForm'
import { PropType, computed, watch, ref } from 'vue'
import { useValidator } from '@/hooks/web/useValidator'
import { ElAlert } from 'element-plus'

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

const rules = computed(() => ({
  name: [{ ...required(), whitespace: true, max: 64 }],
  bot_token: props.actionType === 'add' ? [{ ...required(), whitespace: true }] : []
}))

const formSchema = ref<FormSchema[]>([
  {
    field: 'name',
    label: '机器人名称',
    component: 'Input',
    componentProps: {
      placeholder: '便于区分的备注名，如：上传机器人'
    }
  },
  {
    field: 'bot_token',
    label: 'Bot Token',
    component: 'Input',
    componentProps: {
      placeholder: '由 @BotFather 下发；编辑时留空表示不更换',
      type: 'password',
      showPassword: true
    }
  },
  {
    field: 'help',
    label: '',
    component: 'Input',
    hidden: true,
    colProps: { span: 24 },
    formItemProps: {
      slots: {
        default: () => (
          <ElAlert
            type="info"
            show-icon={false}
            title="机器人账号用于「上传」：把下载好的媒体文件发送到指定频道或群组。需先在目标频道/群组中把机器人设为管理员。"
          />
        )
      }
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
  const valid = await elForm?.validate().catch(() => false)
  if (valid) {
    const formData = await getFormData()
    const token = String(formData.bot_token || '').trim()
    return {
      name: String(formData.name || '').trim(),
      remark: formData.remark || '',
      ...(token ? { bot_token: token } : {}),
      id: props.actionType === 'edit' ? props.currentRow?.id : undefined,
      account_type: 'bot' as const
    }
  }
}

watch(
  () => props.currentRow,
  (currentRow) => {
    if (!currentRow) return
    setValues({
      name: currentRow.name || '',
      remark: currentRow.remark || '',
      bot_token: props.actionType === 'edit' ? '' : currentRow.bot_token
    })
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
