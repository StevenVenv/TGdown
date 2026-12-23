import { readFileSync, readdirSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

// Inspect the offline, CSS-split Vite output. HTML links exclude route-loaded styles.
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const out = resolve(root, process.argv[2] || 'dist')
const read = (file) => readFileSync(file, 'utf8')
const dataDir = join(root, 'src/components/IconPicker/src/data')
const expected = new Set()
for (const file of readdirSync(dataDir).filter((name) => name.startsWith('icons.'))) {
  const names = read(join(dataDir, file)).match(/vi-[\w-]+:[\w-]+/g)
  if (!names) throw new Error('Cannot read icon names from ' + file)
  for (const name of names) expected.add(name)
}
if (!expected.size) throw new Error('No IconPicker data found')

const html = read(join(out, 'index.html'))
const entryFiles = new Set()
for (const [tag] of html.matchAll(/<link\b[^>]*>/gi)) {
  if (!/\brel=["']stylesheet["']/i.test(tag)) continue
  const href = tag.match(/\bhref=["']([^"']+)["']/i)?.[1]
  if (href) entryFiles.add(basename(href.split(/[?#]/)[0]))
}
const assets = join(out, 'assets')
const entry = new Set()
const deferred = new Set()
let entryCssBytes = 0
for (const file of readdirSync(assets).filter((name) => name.endsWith('.css'))) {
  const css = read(join(assets, file))
  const isEntry = entryFiles.has(file)
  if (isEntry) entryCssBytes += Buffer.byteLength(css)
  const icons = isEntry ? entry : deferred
  for (const [, collection, name] of css.matchAll(/\.vi-([\w-]+)\\:([\w-]+)/g)) {
    icons.add('vi-' + collection + ':' + name)
  }
}

const login = [
  'vi-emojione-monotone:sun',
  'vi-emojione-monotone:crescent-moon',
  'vi-ion:language-sharp'
]
const check = (label, names) => {
  if (!names.length) return
  console.error(label + ' (' + names.length + '): ' + names.slice(0, 5).join(', '))
  process.exitCode = 1
}
check(
  'Missing login icons',
  login.filter((name) => !entry.has(name))
)
check(
  'Catalog icons loaded at startup',
  [...expected].filter((name) => entry.has(name))
)
const missing = [...expected].filter((name) => !entry.has(name) && !deferred.has(name))
check('Missing offline icons', missing)
console.log({
  entryCssBytes,
  expectedIcons: expected.size,
  availableIcons: expected.size - missing.length
})
