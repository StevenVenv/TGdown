import type { TagProps } from 'element-plus'

const colors: Record<string, TagProps['type']> = {
  group: 'success',
  supergroup: 'primary',
  channel: 'danger',
  private: 'warning'
}

export const chatTagType = (type: string) => colors[type] || 'info'
