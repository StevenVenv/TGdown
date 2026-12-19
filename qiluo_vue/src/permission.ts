import router from './router'
import { useAppStoreWithOut } from '@/store/modules/app'
import type { RouteRecordRaw } from 'vue-router'
import { useTitle } from '@/hooks/web/useTitle'
import { useNProgress } from '@/hooks/web/useNProgress'
import { usePermissionStoreWithOut } from '@/store/modules/permission'
import { usePageLoading } from '@/hooks/web/usePageLoading'
import { NO_REDIRECT_WHITE_LIST } from '@/constants'
import { useUserStoreWithOut } from '@/store/modules/user'

const { start, done } = useNProgress()

const { loadStart, loadDone } = usePageLoading()

// 初始静态路由条数，用于判断动态路由是否已注入
const STATIC_ROUTE_COUNT = router.getRoutes().length

router.beforeEach(async (to, from, next) => {
  start()
  loadStart()
  const permissionStore = usePermissionStoreWithOut()
  const appStore = useAppStoreWithOut()
  const userStore = useUserStoreWithOut()
  // 仅有 userInfo 而 token 缺失时属于登录态失效，需按未登录处理，
  // 否则会因动态路由未注入而渲染出空白页。
  const isLoggedIn = !!userStore.getUserInfo && !!userStore.getToken
  if (isLoggedIn) {
    if (to.path === '/login') {
      next({ path: '/' })
    } else {
      // 页面刷新后路由表会恢复为初始状态，但 isAddRouters 可能仍为 true，
      // 此时应重新注入动态路由，否则会因匹配不到组件而白屏。
      if (permissionStore.getIsAddRouters && router.getRoutes().length > STATIC_ROUTE_COUNT) {
        next()
        return
      }
      permissionStore.setIsAddRouters(false)

      // 开发者可根据实际情况进行修改
      // Menu definitions can be changed by an administrator while a user
      // session is still active. Refresh them before injecting routes so a
      // persisted roleRouters snapshot cannot keep removed menu entries alive.
      let roleRouters = userStore.getRoleRouters || []
      try {
        await userStore.refersh_router()
        roleRouters = userStore.getRoleRouters || roleRouters
      } catch {
        // Keep the cached routes when the menu endpoint is temporarily unavailable.
      }
      // 是否使用动态路由
      if (appStore.getDynamicRouter) {
        appStore.serverDynamicRouter
          ? await permissionStore.generateRoutes('server', roleRouters as AppCustomRouteRecordRaw[])
          : await permissionStore.generateRoutes('frontEnd', roleRouters as string[])
      } else {
        await permissionStore.generateRoutes('static')
      }

      permissionStore.getAddRouters.forEach((route) => {
        router.addRoute(route as unknown as RouteRecordRaw) // 动态添加可访问路由表
      })
      const redirectPath = from.query.redirect || to.path
      const redirect = decodeURIComponent(redirectPath as string)
      const nextData = to.path === redirect ? { ...to, replace: true } : { path: redirect }
      permissionStore.setIsAddRouters(true)
      // 动态路由注入后必须重新解析目标，否则当前导航仍使用注入前的匹配结果，
      // 会因 matched 为空而渲染出空白页。
      next({ ...nextData, replace: true })
    }
  } else {
    if (NO_REDIRECT_WHITE_LIST.indexOf(to.path) !== -1) {
      next()
    } else {
      next(`/login?redirect=${to.path}`) // 否则全部重定向到登录页
    }
  }
})

router.afterEach((to) => {
  useTitle(to?.meta?.title as string)
  done() // 结束Progress
  loadDone()
})
