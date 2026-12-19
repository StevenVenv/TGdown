import request from '@/axios'

export enum TgAppConfigApi {
  Get = '/tg/app_config/get',
  Save = '/tg/app_config/save'
}

export interface TgAppConfig {
  id: string
  app_id: number
  /** 掩码后的 api_hash，不回显明文 */
  app_hash: string
  /** 是否已配置（false 表示当前使用内置默认值） */
  configured: boolean
  using_fallback: boolean
  effective_app_id: number
  remark?: string
}

export const GetTgAppConfig = (): Promise<IResponse<TgAppConfig>> => {
  return request.get({ url: TgAppConfigApi.Get })
}

export const SaveTgAppConfig = (data: {
  app_id: number
  app_hash?: string
  remark?: string
}): Promise<IResponse<string>> => {
  return request.post({ url: TgAppConfigApi.Save, data })
}
