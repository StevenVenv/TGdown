const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null

export const getRequestErrorMessage = (error: unknown, fallback = '操作失败，请重试'): string => {
  if (!isRecord(error)) return fallback
  const response = error.response
  const data = isRecord(response) ? response.data : undefined
  const message = isRecord(data) ? data.message : undefined
  if (typeof message === 'string' && message.trim()) return message
  return typeof error.message === 'string' && error.message.trim() ? error.message : fallback
}
