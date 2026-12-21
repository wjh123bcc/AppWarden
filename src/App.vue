<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import packageInfo from '../package.json'

interface AppItem {
  id: string
  name: string
  exePath?: string
  icon?: string
  installLocation?: string
  uninstallString?: string
  quietUninstallString?: string
  publisher?: string
  sizeKb?: number
  isLocked: boolean
  source: 'registry' | 'manual'
}

interface ParsedShortcut {
  name: string
  exePath: string
  arguments?: string
  workingDirectory?: string
  iconLocation?: string
  iconBase64?: string
}

interface ResidualItem {
  kind: 'file' | 'directory' | 'registry'
  path: string
  description: string
  selected: boolean
}

interface UninstallResult {
  success: boolean
  pid?: number
  message: string
  logs: string[]
  residuals: ResidualItem[]
  plan?: UninstallPlan
}

interface UninstallPlan {
  program: string
  args: string
  kind: string
  source: string
  requiresAdmin: boolean
  candidates: string[]
}

interface ShortcutStatus {
  ok: boolean
  message: string
  shortcut: string
  hideOnBlur: boolean
}

interface UpdateInfo {
  currentVersion: string
  latestVersion: string
  hasUpdate: boolean
  releaseNotes: string
  releaseUrl: string
  downloadUrl?: string
  publishedAt?: string
  checkedAt: string
  ignored: boolean
  checkError?: string
}

interface AppPreferences {
  globalShortcut: string
  hideOnBlur: boolean
  autoCheckUpdates: boolean
  ignoredVersion?: string
  theme: string
  backdropBlur: boolean
}

interface UninstallLogRecord {
  fileName: string
  appName: string
  success: boolean
  createdAt: string
  lines: string[]
}

const openMenuAppId = ref('')

type Page = 'apps' | 'locked' | 'logs' | 'settings' | 'about'

const apps = ref<AppItem[]>([])
const search = ref('')
const dragActive = ref(false)
const busy = ref(false)
const logs = ref<string[]>([])
const residuals = ref<ResidualItem[]>([])
const status = ref('就绪')
const lastScan = ref('')
const page = ref<Page>('apps')
const selectedAppId = ref('')
const searchInput = ref<HTMLInputElement | null>(null)
const shortcut = ref('Super+Y')
const shortcutDisplay = ref('Win+Y')
const hideOnBlur = ref(false)
const shortcutStatus = ref('')
const recordingShortcut = ref(false)
const recommendedShortcuts = ['Alt+Space', 'Ctrl+Alt+Space', 'Ctrl+Shift+Space']

const theme = ref<'system' | 'dark' | 'light'>('system')
const backdropBlur = ref(false)
const autoCheckUpdates = ref(true)
const ignoredVersion = ref('')
const updateInfo = ref<UpdateInfo | null>(null)
const updateChecking = ref(false)
const updateMessage = ref('')
const unlisteners: UnlistenFn[] = []
const confirmApp = ref<AppItem | null>(null)
const uninstallPlan = ref<UninstallPlan | null>(null)
const customCommand = ref('')
const tryCandidates = ref(true)
const uninstallLogRecords = ref<UninstallLogRecord[]>([])
const failureLogModal = ref(false)
const failureLogTitle = ref('')
const failureLogLines = ref<string[]>([])

const currentVersion = packageInfo.version
const recentLogs = computed(() => logs.value.slice(-100).reverse())

const filteredApps = computed(() => {
  const keyword = search.value.trim().toLowerCase()
  let result = apps.value
  if (page.value === 'locked') result = result.filter(app => app.isLocked)
  if (!keyword) return result
  return result.filter(app =>
    app.name.toLowerCase().includes(keyword) ||
    app.publisher?.toLowerCase().includes(keyword) ||
    app.installLocation?.toLowerCase().includes(keyword) ||
    app.exePath?.toLowerCase().includes(keyword)
  )
})

const lockedCount = computed(() => apps.value.filter(app => app.isLocked).length)

function toDisplayShortcut(value: string) {
  return value
    .replace('Super+', 'Win+')
    .replace('Control+', 'Ctrl+')
    .replace('Alt+', 'Alt+')
}

function normalizeShortcut(value: string) {
  return value
    .replace('Win+', 'Super+')
    .replace('Ctrl+', 'Control+')
}

function applyTheme() {
  const root = document.documentElement
  const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches
  const dark = theme.value === 'dark' || (theme.value === 'system' && prefersDark)
  root.dataset.theme = dark ? 'dark' : 'light'
  root.dataset.glass = backdropBlur.value ? 'true' : 'false'
}

async function refresh() {
  status.value = '正在扫描已安装应用'
  try {
    apps.value = await invoke<AppItem[]>('scan_installed_apps')
    lastScan.value = new Date().toLocaleString()
    status.value = `已找到 ${apps.value.length} 个应用`
  } catch (error) {
    status.value = '扫描失败'
    logs.value.push(String(error))
  }
}

async function handleDrop(paths: string[]) {
  dragActive.value = false
  for (const path of paths) {
    const lower = path.toLowerCase()
    if (!lower.endsWith('.lnk') && !lower.endsWith('.exe')) {
      logs.value.push(`已忽略不支持的拖入文件：${path}`)
      continue
    }
    if (!lower.endsWith('.lnk')) {
      logs.value.push(`请优先拖入桌面快捷方式；已直接解析可执行文件：${path}`)
    }
    busy.value = true
    status.value = '正在解析并锁定'
    try {
      const parsed = await invoke<ParsedShortcut>('parse_shortcut', { path })
      const item = await invoke<AppItem>('lock_app', { parsed })
      const index = apps.value.findIndex(app => app.id === item.id)
      if (index === -1) apps.value.unshift(item)
      else apps.value[index] = item
      logs.value.push(`已锁定：${item.name}`)
      status.value = `已锁定 ${item.name}`
    } catch (error) {
      logs.value.push(String(error))
      status.value = '锁定失败'
    } finally {
      busy.value = false
    }
  }
  await refresh()
}

async function unlock(app: AppItem) {
  if (!window.confirm(`解除锁定“${app.name}”？不会卸载软件。`)) return
  await invoke('unlock_app', { appId: app.id })
  await refresh()
  logs.value.push(`已解除锁定：${app.name}`)
}

async function normalUninstall(app: AppItem) {
  if (!app.uninstallString && app.source === 'registry') {
    logs.value.push(`${app.name} 没有可用的普通卸载命令`)
    return
  }
  if (!window.confirm(`确定执行普通卸载：${app.name}？`)) return
  busy.value = true
  status.value = `正在卸载 ${app.name}`
  try {
    const result = await invoke<UninstallResult>('uninstall_app', { app, customCommand: null })
    logs.value = [...logs.value, ...result.logs]
    status.value = result.message
    await loadUninstallLogs()
    if (!result.success) {
      showFailureLog(app.name, result.logs)
      await recordFailureInLog(app.name, result.logs)
    }
  } catch (error) {
    const failure = [`普通卸载启动失败：${String(error)}`]
    logs.value.push(...failure)
    showFailureLog(app.name, failure)
    await recordFailureInLog(app.name, failure)
  } finally {
    busy.value = false
  }
}

async function forceUninstall(app: AppItem) {
  confirmApp.value = app
  customCommand.value = ''
  tryCandidates.value = true
  uninstallPlan.value = null
  try {
    uninstallPlan.value = await invoke<UninstallPlan>('build_uninstall_plan', {
      app,
      customCommand: null,
      tryCandidates: true,
    })
  } catch (error) {
    logs.value.push(String(error))
  }
}

async function refreshUninstallPlan() {
  if (!confirmApp.value) return
  try {
    uninstallPlan.value = await invoke<UninstallPlan>('build_uninstall_plan', {
      app: confirmApp.value,
      customCommand: customCommand.value.trim() || null,
      tryCandidates: tryCandidates.value,
    })
  } catch (error) {
    uninstallPlan.value = null
    logs.value.push(String(error))
  }
}

async function executeForceUninstall() {
  if (!confirmApp.value) return
  const app = confirmApp.value
  if (!window.confirm(`再次确认：强制卸载“${app.name}”？将结束相关进程和服务并尝试静默卸载。`)) return
  busy.value = true
  status.value = `正在强制卸载 ${app.name}`
  residuals.value = []
  try {
    const result = await invoke<UninstallResult>('force_uninstall', {
      app,
      customCommand: customCommand.value.trim() || null,
      tryCandidates: tryCandidates.value,
    })
    logs.value = [...logs.value, ...result.logs]
    residuals.value = result.residuals
    if (result.plan) uninstallPlan.value = result.plan
    status.value = result.message
    await loadUninstallLogs()
    if (!result.success) {
      showFailureLog(app.name, result.logs)
    }
  } catch (error) {
    const failure = [`强制卸载失败：${String(error)}`]
    logs.value.push(...failure)
    status.value = '强制卸载失败'
    showFailureLog(app.name, failure)
    await recordFailureInLog(app.name, failure)
  } finally {
    busy.value = false
    confirmApp.value = null
  }
}

async function openLocation(app: AppItem) {
  const path = app.installLocation || app.exePath
  if (!path) return
  try {
    await invoke('open_install_location', { path })
  } catch (error) {
    logs.value.push(String(error))
  }
}

async function cleanup() {
  const selected = residuals.value.filter(item => item.selected)
  if (!selected.length) return
  if (!window.confirm(`确认删除/清理已勾选的 ${selected.length} 项残留？此操作不可撤销。`)) return
  busy.value = true
  try {
    const result = await invoke<string[]>('cleanup_residuals', { items: selected })
    logs.value = [...logs.value, ...result]
    residuals.value = residuals.value.filter(item => !item.selected)
  } catch (error) {
    logs.value.push(String(error))
  } finally {
    busy.value = false
  }
}

async function loadShortcutAndPreferences() {
  try {
    const statusResult = await invoke<ShortcutStatus>('get_global_shortcut')
    shortcut.value = statusResult.shortcut
    shortcutDisplay.value = toDisplayShortcut(statusResult.shortcut)
    hideOnBlur.value = statusResult.hideOnBlur
    shortcutStatus.value = statusResult.message
  } catch (error) {
    shortcutStatus.value = String(error)
  }

  try {
    const preferences = await invoke<AppPreferences>('get_app_preferences')
    shortcut.value = preferences.globalShortcut
    shortcutDisplay.value = toDisplayShortcut(preferences.globalShortcut)
    hideOnBlur.value = preferences.hideOnBlur
    autoCheckUpdates.value = preferences.autoCheckUpdates
    ignoredVersion.value = preferences.ignoredVersion || ''
    theme.value = (preferences.theme as 'system' | 'dark' | 'light') || 'system'
    backdropBlur.value = preferences.backdropBlur
    applyTheme()
  } catch (error) {
    logs.value.push(`读取设置失败：${error}`)
  }
}

async function saveShortcut(value: string) {
  try {
    const result = await invoke<ShortcutStatus>('set_global_shortcut', { shortcut: normalizeShortcut(value) })
    shortcut.value = result.shortcut
    shortcutDisplay.value = toDisplayShortcut(result.shortcut)
    hideOnBlur.value = result.hideOnBlur
    shortcutStatus.value = result.message
  } catch (error) {
    shortcutStatus.value = String(error)
  }
}

async function toggleHideOnBlur() {
  try {
    const result = await invoke<ShortcutStatus>('set_hide_on_blur', { hideOnBlur: hideOnBlur.value })
    shortcutStatus.value = result.message
  } catch (error) {
    shortcutStatus.value = String(error)
  }
}

async function savePreferences() {
  try {
    await invoke('set_update_preferences', {
      autoCheckUpdates: autoCheckUpdates.value,
      ignoredVersion: ignoredVersion.value || null,
      theme: theme.value,
      backdropBlur: backdropBlur.value,
    })
    applyTheme()
  } catch (error) {
    logs.value.push(`保存设置失败：${error}`)
  }
}

async function restoreDefaults() {
  theme.value = 'system'
  backdropBlur.value = false
  autoCheckUpdates.value = true
  hideOnBlur.value = false
  ignoredVersion.value = ''
  await Promise.all([
    saveShortcut('Super+Y'),
    toggleHideOnBlur(),
    savePreferences(),
  ])
}

function eventToShortcut(event: KeyboardEvent) {
  if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) return null
  const modifiers: string[] = []
  if (event.metaKey) modifiers.push('Super')
  if (event.ctrlKey) modifiers.push('Control')
  if (event.altKey) modifiers.push('Alt')
  if (event.shiftKey) modifiers.push('Shift')
  let key = event.key
  if (['Meta', 'Control', 'Alt', 'Shift'].includes(key)) return null
  if (key === ' ') key = 'Space'
  else if (key.length === 1) key = key.toUpperCase()
  else {
    const keyMap: Record<string, string> = {
      ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right',
      Enter: 'Enter', Backspace: 'Backspace', Delete: 'Delete', Tab: 'Tab',
      Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown',
    }
    key = keyMap[key] || key
  }
  return [...modifiers, key].join('+')
}

async function onGlobalKeydown(event: KeyboardEvent) {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault()
    searchInput.value?.focus()
    return
  }
  if (recordingShortcut.value) {
    event.preventDefault()
    event.stopPropagation()
    if (event.key === 'Escape') {
      recordingShortcut.value = false
      shortcutStatus.value = '快捷键录制已取消'
      return
    }
    const captured = eventToShortcut(event)
    if (captured) {
      recordingShortcut.value = false
      await saveShortcut(captured)
    }
    return
  }
  if (event.key === 'Escape') await invoke('hide_window')
}

async function checkForUpdate(force = false) {
  updateChecking.value = true
  if (force) updateMessage.value = '正在检查最新版本…'
  try {
    const result = await invoke<UpdateInfo>('check_for_update', { force })
    updateInfo.value = result
    if (result.hasUpdate) {
      updateMessage.value = `发现新版本 v${result.latestVersion}`
    } else if (force) {
      updateMessage.value = result.ignored
        ? `已忽略 v${result.latestVersion}，当前版本 v${result.currentVersion}`
        : `当前已是最新版本 v${result.currentVersion}`
    } else {
      updateMessage.value = ''
    }
  } catch (error) {
    if (force) updateMessage.value = `检查更新失败：${String(error)}`
  } finally {
    updateChecking.value = false
  }
}

async function openRelease() {
  const url = updateInfo.value?.releaseUrl
  if (!url) return
  try {
    await invoke('open_release_page', { url })
  } catch (error) {
    updateMessage.value = `无法打开 Release：${String(error)}`
  }
}

async function openGithubRepository() {
  try {
    await invoke('open_release_page', { url: 'https://github.com/wjh123bcc/AppWarden/' })
  } catch (error) {
    updateMessage.value = `无法打开 GitHub：${String(error)}`
  }
}

async function ignoreUpdate() {
  if (!updateInfo.value) return
  ignoredVersion.value = updateInfo.value.latestVersion
  await savePreferences()
  await checkForUpdate(true)
  updateMessage.value = `已忽略新版本 v${updateInfo.value.latestVersion}`
}

function formatSize(size?: number) {
  if (!size) return '未知大小'
  if (size < 1024) return `${size} KB`
  return `${(size / 1024).toFixed(1)} MB`
}

function formatReleaseNotes(notes: string) {
  const plain = notes.replace(/[#*`>\[\]()]/g, '').replace(/\r?\n/g, ' ').trim()
  return plain.length > 180 ? `${plain.slice(0, 180)}…` : plain
}

async function loadUninstallLogs() {
  try {
    uninstallLogRecords.value = await invoke<UninstallLogRecord[]>('get_uninstall_logs')
  } catch (error) {
    logs.value.push(`读取卸载日志失败：${String(error)}`)
  }
}

async function openUninstallLogFolder() {
  try {
    await invoke('open_uninstall_logs')
  } catch (error) {
    logs.value.push(`打开卸载日志目录失败：${String(error)}`)
  }
}

async function recordFailureInLog(appName: string, lines: string[]) {
  try {
    await invoke('record_uninstall_log', {
      appName,
      success: false,
      lines,
    })
  } catch {
    // 日志保存失败时仍保留界面弹窗内容。
  }
  await loadUninstallLogs()
}

function showFailureLog(appName: string, lines: string[]) {
  failureLogTitle.value = `${appName} 卸载失败`
  failureLogLines.value = lines.length
    ? lines
    : ['卸载未完成，未返回详细日志']
  failureLogModal.value = true
  page.value = 'logs'
}

onMounted(async () => {
  applyTheme()
  await refresh()
  await loadShortcutAndPreferences()
  await loadUninstallLogs()

  const tauriWindow = getCurrentWindow()
  unlisteners.push(await tauriWindow.onDragDropEvent((event) => {
    if (event.payload.type === 'over') dragActive.value = true
    if (event.payload.type === 'leave') dragActive.value = false
    if (event.payload.type === 'drop') handleDrop(event.payload.paths)
  }))
  unlisteners.push(await listen('appwarden://focus-search', () => {
    requestAnimationFrame(() => searchInput.value?.focus())
  }))

  globalThis.addEventListener('keydown', onGlobalKeydown)
  const media = window.matchMedia('(prefers-color-scheme: dark)')
  media.addEventListener('change', applyTheme)
  ;(window as unknown as { __appwardenThemeMedia?: MediaQueryList }).__appwardenThemeMedia = media

  if (autoCheckUpdates.value) {
    window.setTimeout(() => checkForUpdate(false), 3500)
  }
})

onUnmounted(() => {
  globalThis.removeEventListener('keydown', onGlobalKeydown)
  unlisteners.forEach(unlisten => unlisten())
  const media = (window as unknown as { __appwardenThemeMedia?: MediaQueryList }).__appwardenThemeMedia
  media?.removeEventListener('change', applyTheme)
})
</script>

<template>
  <div class="app-shell">
    <aside class="sidebar">
      <button class="brand" @click="page = 'apps'">
        <span class="brand-mark">A</span>
        <span>
          <strong>AppWarden</strong>
          <small>应用管理</small>
        </span>
      </button>

      <nav class="nav-list">
        <button :class="{ active: page === 'apps' }" @click="page = 'apps'">
          <svg viewBox="0 0 24 24"><rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/></svg>
          <span>全部应用</span>
          <b>{{ apps.length }}</b>
        </button>
        <button :class="{ active: page === 'locked' }" @click="page = 'locked'">
          <svg viewBox="0 0 24 24"><rect x="5" y="10" width="14" height="10" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/></svg>
          <span>已锁定</span>
          <b>{{ lockedCount }}</b>
        </button>
        <button :class="{ active: page === 'logs' }" @click="page = 'logs'">
          <svg viewBox="0 0 24 24"><path d="M6 3h12v18H6z"/><path d="M9 7h6M9 11h6M9 15h4"/></svg>
          <span>卸载记录</span>
        </button>
      </nav>

      <div class="nav-bottom">
        <button :class="{ active: page === 'settings' }" @click="page = 'settings'">
          <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .34 1.88l.06.06-1.42 1.42-.06-.06a1.7 1.7 0 0 0-1.88-.34 1.7 1.7 0 0 0-1.04 1.56V19.6h-2v-.08A1.7 1.7 0 0 0 12.34 18a1.7 1.7 0 0 0-1.88.34l-.06.06-1.42-1.42.06-.06A1.7 1.7 0 0 0 9.38 15a1.7 1.7 0 0 0-1.56-1.04H7.7v-2h.12A1.7 1.7 0 0 0 9.38 10.9a1.7 1.7 0 0 0-.34-1.88l-.06-.06 1.42-1.42.06.06A1.7 1.7 0 0 0 12.34 7a1.7 1.7 0 0 0 1.04-1.56V5.3h2v.14A1.7 1.7 0 0 0 16.44 7a1.7 1.7 0 0 0 1.88-.34l.06-.06 1.42 1.42-.06.06A1.7 1.7 0 0 0 19.4 10a1.7 1.7 0 0 0 1.56 1.04h.14v2h-.14A1.7 1.7 0 0 0 19.4 15z"/></svg>
          <span>设置</span>
        </button>
        <button :class="{ active: page === 'about' }" @click="page = 'about'">
          <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7v.01"/></svg>
          <span>关于</span>
        </button>
      </div>
    </aside>

    <div class="workarea">
      <header class="topbar">
        <label class="search-box">
          <svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="6"/><path d="M16 16l5 5"/></svg>
          <input ref="searchInput" v-model="search" placeholder="搜索应用、发布者或安装路径" />
          <kbd>Ctrl K</kbd>
        </label>
        <div class="top-actions">
          <button class="icon-button" title="刷新" :disabled="busy" @click="refresh">
            <svg viewBox="0 0 24 24"><path d="M20 11a8 8 0 1 0-2.34 5.66"/><path d="M20 4v7h-7"/></svg>
          </button>
          <button class="icon-button" title="快捷键设置" @click="page = 'settings'">
            <svg viewBox="0 0 24 24"><rect x="3" y="6" width="18" height="12" rx="2"/><path d="M7 10h.01M11 10h.01M15 10h.01M7 14h10"/></svg>
          </button>
        </div>
      </header>

      <main class="content">
        <section v-if="failureLogModal" class="failure-log-modal" role="dialog" aria-modal="true">
          <div class="failure-log-dialog">
            <div class="failure-log-head">
              <div>
                <p class="eyebrow">卸载失败</p>
                <h2>{{ failureLogTitle }}</h2>
              </div>
              <button class="icon-button" title="关闭" @click="failureLogModal = false">×</button>
            </div>
            <div class="failure-log-body">
              <div v-for="(line, index) in failureLogLines" :key="index">{{ line }}</div>
            </div>
            <div class="failure-log-actions">
              <button class="secondary" @click="openUninstallLogFolder">打开日志目录</button>
              <button class="primary" @click="failureLogModal = false">关闭</button>
            </div>
          </div>
        </section>

        <section v-if="confirmApp" class="force-confirm">
          <div class="force-confirm-head">
            <div>
              <p class="eyebrow">危险操作确认</p>
              <h2>强制卸载 {{ confirmApp.name }}</h2>
            </div>
            <button class="icon-button" title="关闭" @click="confirmApp = null">×</button>
          </div>
          <div v-if="uninstallPlan" class="plan-grid">
            <div><span>卸载器类型</span><strong>{{ uninstallPlan.kind }}</strong></div>
            <div><span>来源</span><strong>{{ uninstallPlan.source }}</strong></div>
            <div class="command-preview"><span>执行命令</span><code>{{ uninstallPlan.program }} {{ uninstallPlan.args }}</code></div>
          </div>
          <p v-else class="setting-status">未找到可用卸载器，请填写高级自定义命令。</p>
          <label class="switch-row confirm-switch">
            <span><strong>自动尝试多个静默参数</strong><small>按顺序尝试 /S、/silent、/quiet 等候选参数</small></span>
            <input v-model="tryCandidates" type="checkbox" @change="refreshUninstallPlan" />
          </label>
          <label class="custom-command">
            <span>自定义卸载命令（高级，可包含参数）</span>
            <input v-model="customCommand" placeholder="例如 C:\Program Files (x86)\App\uninst.exe /S" @change="refreshUninstallPlan" />
          </label>
          <div class="force-confirm-actions">
            <button class="secondary" @click="confirmApp = null">取消</button>
            <button class="danger" :disabled="busy" @click="executeForceUninstall">确认强制卸载</button>
          </div>
        </section>

        <section v-if="updateInfo?.hasUpdate" class="update-banner">
          <div class="update-icon">↑</div>
          <div class="update-copy">
            <strong>发现新版本 v{{ updateInfo.latestVersion }}</strong>
            <p>{{ formatReleaseNotes(updateInfo.releaseNotes) || '更新已发布，查看 Release 了解详细内容。' }}</p>
          </div>
          <div class="update-actions">
            <button class="secondary" @click="ignoreUpdate">忽略此版本</button>
            <button class="primary" @click="openRelease">下载更新</button>
            <button class="icon-button" title="关闭提示" @click="updateInfo = { ...updateInfo, hasUpdate: false }">×</button>
          </div>
        </section>

        <template v-if="page === 'apps' || page === 'locked'">
          <div class="page-heading">
            <div>
              <p class="eyebrow">{{ page === 'locked' ? '管理记录' : '应用管理' }}</p>
              <h1>{{ page === 'locked' ? '已锁定应用' : '已安装应用' }}</h1>
              <p>{{ filteredApps.length }} 个应用 · 最后扫描 {{ lastScan || '尚未扫描' }}</p>
            </div>
          </div>

          <button
            class="drop-strip"
            :class="{ active: dragActive }"
            @dragenter.prevent="dragActive = true"
            @dragleave.prevent="dragActive = false"
            @dragover.prevent
          >
            <svg viewBox="0 0 24 24"><path d="M12 3v12M7 10l5 5 5-5"/><path d="M5 21h14"/></svg>
            <span>
              <strong>将桌面快捷方式（.lnk）或 .exe 拖到这里锁定</strong>
              <small>优先使用 .lnk，可解析真实目标程序</small>
            </span>
          </button>

          <section class="app-table">
            <div class="table-head">
              <span>应用</span>
              <span>发布者</span>
              <span>大小</span>
              <span>来源</span>
              <span>状态</span>
              <span>操作</span>
            </div>
            <button
              v-for="app in filteredApps"
              :key="app.id"
              class="app-row"
              :class="{ selected: selectedAppId === app.id }"
              @click="selectedAppId = app.id"
            >
              <span class="app-name">
                <span class="app-icon">
                  <img v-if="app.icon" :src="app.icon" :alt="app.name" />
                  <span v-else>{{ app.name.slice(0, 1).toUpperCase() }}</span>
                </span>
                <span>
                  <strong>{{ app.name }}</strong>
                  <small>{{ app.installLocation || app.exePath || '位置未知' }}</small>
                </span>
              </span>
              <span class="muted">{{ app.publisher || '未知发布者' }}</span>
              <span class="muted">{{ app.sizeKb ? formatSize(app.sizeKb) : '未知大小' }}</span>
              <span><em class="source-tag">{{ app.source === 'manual' ? '手动锁定' : '注册表' }}</em></span>
              <span class="status-dot">
                <i :class="{ locked: app.isLocked }"></i>
                {{ app.isLocked ? '已锁定' : '未锁定' }}
              </span>
              <span class="row-actions" @click.stop>
                <button class="danger uninstall-main" title="强制卸载" :disabled="busy" @click="forceUninstall(app)">卸载</button>
                <div class="row-menu">
                  <button
                    class="menu-trigger"
                    title="更多操作"
                    @click.stop="openMenuAppId = openMenuAppId === app.id ? '' : app.id"
                  >•••</button>
                  <div v-if="openMenuAppId === app.id" class="menu-popup">
                    <button :disabled="busy" @click="openMenuAppId = ''; normalUninstall(app)">普通卸载</button>
                    <button @click="openMenuAppId = ''; openLocation(app)">打开安装位置</button>
                    <button v-if="app.isLocked" @click="openMenuAppId = ''; unlock(app)">解除锁定</button>
                  </div>
                </div>
              </span>
            </button>
            <div v-if="!filteredApps.length" class="empty-state">
              <strong>没有匹配的应用</strong>
              <span>尝试修改搜索条件或拖入桌面快捷方式。</span>
            </div>
          </section>
        </template>

        <template v-else-if="page === 'logs'">
          <div class="page-heading">
            <div><p class="eyebrow">操作历史</p><h1>卸载记录与日志</h1><p>最近持久化日志与本次会话记录</p></div>
            <button class="secondary" @click="openUninstallLogFolder">打开日志目录</button>
          </div>
          <section v-if="uninstallLogRecords.length" class="saved-log-panel">
            <div
              v-for="record in uninstallLogRecords"
              :key="record.fileName"
              class="saved-log-row"
            >
              <button class="saved-log-main" @click="showFailureLog(record.appName, record.lines)">
                <i :class="{ success: record.success }"></i>
                <span>
                  <strong>{{ record.appName }} · {{ record.success ? '成功' : '失败' }}</strong>
                  <small>{{ record.createdAt || record.fileName }}</small>
                </span>
              </button>
            </div>
          </section>
          <section class="log-panel">
            <div v-for="(line, index) in recentLogs" :key="index" class="log-line">
              <span>{{ String(recentLogs.length - index).padStart(3, '0') }}</span>
              <code>{{ line }}</code>
            </div>
            <div v-if="!recentLogs.length" class="empty-state"><strong>暂无日志</strong><span>执行卸载或锁定操作后会显示在这里。</span></div>
          </section>
        </template>

        <template v-else-if="page === 'settings'">
          <div class="page-heading">
            <div><p class="eyebrow">偏好与行为</p><h1>设置</h1><p>外观、快捷键与更新检测</p></div>
          </div>

          <section class="settings-grid">
            <article class="settings-card">
              <h2>外观</h2>
              <label>
                <span>主题</span>
                <select v-model="theme" @change="savePreferences">
                  <option value="system">跟随系统</option>
                  <option value="dark">深色</option>
                  <option value="light">浅色</option>
                </select>
              </label>
              <label class="switch-row">
                <span><strong>毛玻璃效果</strong><small>侧边栏和卡片使用半透明效果</small></span>
                <input v-model="backdropBlur" type="checkbox" @change="savePreferences" />
              </label>
            </article>

            <article class="settings-card">
              <h2>全局快捷键</h2>
              <div class="shortcut-row">
                <button
                  class="shortcut-key"
                  :class="{ recording: recordingShortcut }"
                  @click="recordingShortcut = true"
                >{{ recordingShortcut ? '请按下组合键…' : shortcutDisplay }}</button>
                <button class="secondary" @click="saveShortcut('Super+Y')">恢复默认（Win+Y）</button>
              </div>
              <p class="setting-status">{{ shortcutStatus || '正在检查快捷键状态…' }}</p>
              <div class="recommended">
                <span>推荐：</span>
                <button v-for="item in recommendedShortcuts" :key="item" @click="saveShortcut(item)">{{ item }}</button>
              </div>
              <label class="switch-row">
                <span><strong>失焦自动隐藏</strong><small>窗口失去焦点时自动隐藏</small></span>
                <input v-model="hideOnBlur" type="checkbox" @change="toggleHideOnBlur" />
              </label>
            </article>

            <article class="settings-card">
              <h2>软件更新</h2>
              <label class="switch-row">
                <span><strong>启动时自动检查更新</strong><small>启动 3～5 秒后静默检查一次</small></span>
                <input v-model="autoCheckUpdates" type="checkbox" @change="savePreferences" />
              </label>
              <label>
                <span>忽略版本</span>
                <input v-model="ignoredVersion" placeholder="例如 0.0.2" @change="savePreferences" />
              </label>
              <button class="primary" :disabled="updateChecking" @click="checkForUpdate(true)">
                {{ updateChecking ? '正在检查…' : '检查更新' }}
              </button>
            </article>

            <article class="settings-card">
              <h2>重置</h2>
              <p class="muted">恢复主题、毛玻璃、全局快捷键、失焦和更新偏好。</p>
              <button class="secondary" @click="restoreDefaults">恢复默认设置</button>
            </article>
          </section>
        </template>

        <template v-else-if="page === 'about'">
          <div class="page-heading">
            <div><p class="eyebrow">关于 AppWarden</p><h1>应用管理与强制卸载工具</h1><p>Windows 11 精简桌面工具</p></div>
          </div>
          <section class="about-grid">
            <article class="about-card">
              <div class="about-mark">A</div>
              <div>
                <h2>AppWarden</h2>
                <p>轻量、快速地管理已安装应用、锁定桌面快捷方式，并提供受控的强制卸载与残留清理。</p>
              </div>
            </article>
            <article class="settings-card">
              <h2>版本信息</h2>
              <dl>
                <div><dt>当前版本</dt><dd>v{{ updateInfo?.currentVersion || currentVersion }}</dd></div>
                <div><dt>最新版本</dt><dd>{{ updateInfo?.latestVersion ? `v${updateInfo.latestVersion}` : '尚未检查' }}</dd></div>
                <div><dt>检查时间</dt><dd>{{ updateInfo?.checkedAt ? new Date(updateInfo.checkedAt).toLocaleString() : '尚未检查' }}</dd></div>
              </dl>
              <button class="primary" :disabled="updateChecking" @click="checkForUpdate(true)">
                {{ updateChecking ? '正在检查…' : '检查更新' }}
              </button>
              <p v-if="updateMessage" class="setting-status">{{ updateMessage }}</p>
            </article>
            <article class="settings-card">
              <h2>链接</h2>
              <button class="link-button" @click="openGithubRepository">打开 GitHub 仓库</button>
              <button class="link-button" @click="openRelease" :disabled="!updateInfo?.releaseUrl">打开最新 Release</button>
              <p class="license">开源协议：MIT</p>
            </article>
          </section>
        </template>

        <aside v-if="residuals.length" class="residual-panel">
          <div class="residual-head"><h2>残留清理</h2><button class="danger" :disabled="busy" @click="cleanup">清理已选</button></div>
          <label v-for="item in residuals" :key="item.path">
            <input v-model="item.selected" type="checkbox" />
            <span><strong>{{ item.description }}</strong><small>{{ item.path }}</small></span>
          </label>
        </aside>
      </main>

      <footer class="statusbar">
        <span>v{{ currentVersion }}</span>
        <span>{{ apps.length }} 个应用</span>
        <span>{{ lockedCount }} 个已锁定</span>
        <span v-if="updateInfo?.hasUpdate" class="update-status" @click="page = 'about'">有新版本 v{{ updateInfo.latestVersion }}</span>
        <span v-else class="update-status">{{ updateMessage || '更新状态正常' }}</span>
        <span class="admin"><i></i>管理员</span>
      </footer>
    </div>
  </div>
</template>
