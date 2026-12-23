import request from '@/axios'

export enum TgProxyApi {
  Get = '/tg/proxy/get',
  Save = '/tg/proxy/save',
  Test = '/tg/proxy/test',
  TestDirect = '/tg/proxy/test_direct',
  TestSaved = '/tg/proxy/test_saved'
}

export interface TgProxyConfig {
  id: string
  enable: string
  proxy_type: string
  host: string
  port: number
  username: string
  /** 是否已设置密码（不返回明文） */
  has_password: boolean
  remark?: string
  last_check_at?: string
  last_check_ok: string
  last_latency: number
  last_error?: string
}

export interface TgProxySavePayload {
  enable: string
  proxy_type: string
  host: string
  port: number
  username: string
  /** 不传表示不修改密码；传空字符串表示清除 */
  password?: string
  remark?: string
}

export interface ProxyTestResult {
  ok: boolean
  latency_ms: number
  message: string
  exit_ip?: string
}

export interface DirectCheck {
  ok: boolean
  latency_ms: number
  message: string
}

export interface DirectResult {
  account: DirectCheck
  bot: DirectCheck
}

export const TestDirectTg = (): Promise<IResponse<DirectResult>> => {
  return request.post({ url: TgProxyApi.TestDirect, timeout: 10000 })
}

export const GetTgProxy = (): Promise<IResponse<TgProxyConfig>> => {
  return request.get({ url: TgProxyApi.Get })
}

export const SaveTgProxy = (data: TgProxySavePayload): Promise<IResponse<string>> => {
  return request.post({ url: TgProxyApi.Save, data })
}

export const TestTgProxy = (data: {
  host: string
  port: number
  username: string
  password: string
}): Promise<IResponse<ProxyTestResult>> => {
  return request.post({ url: TgProxyApi.Test, data, timeout: 30000 })
}

export const TestSavedTgProxy = (): Promise<IResponse<ProxyTestResult>> => {
  return request.post({ url: TgProxyApi.TestSaved, timeout: 30000 })
}
