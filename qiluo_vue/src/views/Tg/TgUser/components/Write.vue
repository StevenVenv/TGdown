<script setup lang="tsx">
import { Form, FormSchema } from '@/components/Form'
import { useForm } from '@/hooks/web/useForm'
import { PropType, computed, ref, watch } from 'vue'
import { useValidator } from '@/hooks/web/useValidator'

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

const rules = computed(() => ({ name: [{ ...required(), whitespace: true, max: 64 }] }))

const formSchema = ref<FormSchema[]>([
  {
    field: 'name',
    label: '账号名称',
    component: 'Input',
    componentProps: {
      placeholder: '便于区分的备注名，如：我的主号'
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
    // 该页面只管理个人账号，类型固定为 tg
    return {
      name: String(formData.name || '').trim(),
      phone: String(formData.phone || '').trim(),
      remark: formData.remark || '',
      id: props.actionType === 'edit' ? props.currentRow?.id : undefined,
      account_type: 'tg'
    }
  }
}

watch(
  () => props.currentRow,
  (currentRow) => {
    if (!currentRow) return
    setValues({
      name: currentRow.name || '',
      phone: currentRow.phone || '',
      remark: currentRow.remark || ''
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
