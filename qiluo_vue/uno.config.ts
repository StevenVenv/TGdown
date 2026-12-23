import { defineConfig, toEscapedSelector as e, presetUno, presetIcons } from 'unocss'
import { lookupCollection } from '@iconify/json'
import transformerVariantGroup from '@unocss/transformer-variant-group'
import { ICON_PREFIX } from './src/constants'

// IconPicker 的数千个图标同时请求同一图标集。首次读取尚未完成时也复用它。
const lazyCollection = (name: string) => {
  let pending: ReturnType<typeof lookupCollection> | undefined
  return () => (pending ??= lookupCollection(name))
}

export const createUnoConfig = (onlineIcons = false) =>
  defineConfig({
    // 登录页只需主题和语言图标。菜单和图标选择器按需引入完整离线图标库。
    postprocess(util) {
      if (/^\.vi-(ep|ant-design|tdesign)\\:/.test(util.selector)) util.layer = 'catalog'
    },
    rules: [
      [
        /^overflow-ellipsis$/,
        ([], { rawSelector }) => {
          const selector = e(rawSelector)
          return `
${selector} {
  text-overflow: ellipsis;
}
`
        }
      ],
      [
        /^custom-hover$/,
        ([], { rawSelector }) => {
          const selector = e(rawSelector)
          return `
${selector} {
  display: flex;
  height: 100%;
  padding: 1px 10px 0;
  cursor: pointer;
  align-items: center;
  transition: background var(--transition-time-02);
}
/* you can have multiple rules */
${selector}:hover {
  background-color: var(--top-header-hover-color);
}
.dark ${selector}:hover {
  background-color: var(--el-bg-color-overlay);
}
`
        }
      ],
      [
        /^layout-border__left$/,
        ([], { rawSelector }) => {
          const selector = e(rawSelector)
          return `
${selector}:before {
  content: "";
  position: absolute;
  top: 0;
  left: 0;
  width: 1px;
  height: 100%;
  background-color: var(--el-border-color);
  z-index: 3;
}
`
        }
      ],
      [
        /^layout-border__right$/,
        ([], { rawSelector }) => {
          const selector = e(rawSelector)
          return `
${selector}:after {
  content: "";
  position: absolute;
  top: 0;
  right: 0;
  width: 1px;
  height: 100%;
  background-color: var(--el-border-color);
  z-index: 3;
}
`
        }
      ],
      [
        /^layout-border__top$/,
        ([], { rawSelector }) => {
          const selector = e(rawSelector)
          return `
${selector}:before {
  content: "";
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
  height: 1px;
  background-color: var(--el-border-color);
  z-index: 3;
}
`
        }
      ],
      [
        /^layout-border__bottom$/,
        ([], { rawSelector }) => {
          const selector = e(rawSelector)
          return `
${selector}:after {
  content: "";
  position: absolute;
  bottom: 0;
  left: 0;
  width: 100%;
  height: 1px;
  background-color: var(--el-border-color);
  z-index: 3;
}
`
        }
      ]
    ],
    presets: [
      presetUno({ dark: 'class', attributify: false }),
      ...(onlineIcons
        ? []
        : [
            presetIcons({
              autoInstall: false,
              prefix: ICON_PREFIX,
              collections: {
                ep: lazyCollection('ep'),
                'ant-design': lazyCollection('ant-design'),
                tdesign: lazyCollection('tdesign')
              }
            })
          ])
    ],
    transformers: [transformerVariantGroup()],
    content: {
      pipeline: {
        include: [/\.(vue|svelte|[jt]sx|mdx?|astro|elm|php|phtml|html|ts)($|\?)/]
      }
    }
  })

export default createUnoConfig()
