<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'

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
}

interface ShortcutStatus {
  ok: boolean
  message: string
  shortcut: string
  hideOnBlur: boolean
}

const apps = ref<AppItem[]>([])
const search = ref('')
const dragActive = ref(false)
const busy = ref(false)
const logs = ref<string[]>([])
const residuals = ref<ResidualItem[]>([])
const status = ref('就绪')
const searchInput = ref<HTMLInputElement | null>(null)
const settingsOpen = ref(false)
const shortcut = ref('Super+Y')
const shortcutDisplay = ref('Win+Y')
const hideOnBlur = ref(false)
const shortcutStatus = ref('')
const recordingShortcut = ref(false)
const recommendedShortcuts = ['Alt+Space', 'Ctrl+Alt+Space', 'Ctrl+Shift+Space']

function toDisplayShortcut(value: string) {
  return value
    .replace('Super+', 'Win+')
    .replace('Control+', 'Ctrl+')
    .replace('CommandOrControl+', 'Ctrl+')
}

function normalizeShortcut(value: string) {
  return value
    .replace('Win+', 'Super+')
    .replace('Ctrl+', 'Control+')
}

async function loadShortcut() {
  try {
    const result = await invoke<ShortcutStatus>('get_global_shortcut')
    shortcut.value = result.shortcut
    shortcutDisplay.value = toDisplayShortcut(result.shortcut)
    hideOnBlur.value = result.hideOnBlur
    shortcutStatus.value = result.message
  } catch (error) {
    shortcutStatus.value = String(error)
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
  else if (key === 'Escape') key = 'Escape'
  else if (key.length === 1) key = key.toUpperCase()
  else {
    const keyMap: Record<string, string> = {
      ArrowUp: 'Up',
      ArrowDown: 'Down',
      ArrowLeft: 'Left',
      ArrowRight: 'Right',
      Enter: 'Enter',
      Backspace: 'Backspace',
      Delete: 'Delete',
      Tab: 'Tab',
      Home: 'Home',
      End: 'End',
      PageUp: 'PageUp',
      PageDown: 'PageDown',
    }
    key = keyMap[key] || key
  }

  return [...modifiers, key].join('+')
}

async function onGlobalKeydown(event: KeyboardEvent) {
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

  if (event.key === 'Escape') {
    await invoke('hide_window')
  }
}

const filteredApps = computed(() => {
  const keyword = search.value.trim().toLowerCase()
  if (!keyword) return apps.value
  return apps.value.filter(app =>
    app.name.toLowerCase().includes(keyword) ||
    app.publisher?.toLowerCase().includes(keyword)
  )
})

async function refresh() {
  status.value = '正在扫描已安装应用'
  try {
    apps.value = await invoke<AppItem[]>('scan_installed_apps')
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
    if (!lower.endsWith('.lnk') && !lower.endsWith('.exe')) continue
    busy.value = true
    status.value = '正在解析并锁定'
    try {
      const parsed = await invoke<ParsedShortcut>('parse_shortcut', { path })
      const item = await invoke<AppItem>('lock_app', { parsed })
      const index = apps.value.findIndex(app => app.id === item.id)
      if (index === -1) apps.value.unshift(item)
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
    const result = await invoke<UninstallResult>('uninstall_app', { app })
    logs.value = [...logs.value, ...result.logs]
    status.value = result.message
  } catch (error) {
    logs.value.push(String(error))
  } finally {
    busy.value = false
  }
}

async function forceUninstall(app: AppItem) {
  if (!window.confirm(`强制卸载“${app.name}”？\n\n将结束相关进程、尝试静默卸载，并关闭阻挠窗口。卸载后残留必须二次确认。`)) return
  busy.value = true
  status.value = `正在强制卸载 ${app.name}`
  residuals.value = []
  try {
    const result = await invoke<UninstallResult>('force_uninstall', { app })
    logs.value = [...logs.value, ...result.logs]
    residuals.value = result.residuals
    status.value = result.message
  } catch (error) {
    logs.value.push(String(error))
    status.value = '强制卸载失败'
  } finally {
    busy.value = false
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

function formatSize(size?: number) {
  if (!size) return '未知大小'
  if (size < 1024) return `${size} KB`
  return `${(size / 1024).toFixed(1)} MB`
}

onMounted(async () => {
  await refresh()
  await loadShortcut()
  const window = getCurrentWindow()
  await window.onDragDropEvent((event) => {
    if (event.payload.type === 'over') dragActive.value = true
    if (event.payload.type === 'leave') dragActive.value = false
    if (event.payload.type === 'drop') handleDrop(event.payload.paths)
  })

  await listen('appwarden://focus-search', () => {
    requestAnimationFrame(() => {
      searchInput.value?.focus()
      searchInput.value?.select()
    })
  })

  globalThis.addEventListener('keydown', onGlobalKeydown)
  globalThis.addEventListener('beforeunload', () => {
    globalThis.removeEventListener('keydown', onGlobalKeydown)
  })
  globalThis.addEventListener('blur', () => {
    if (hideOnBlur.value) {
      invoke('hide_window')
    }
  })
})
</script>

<template>
  <main class="min-h-screen bg-[#0b0d10] text-slate-200">
    <div class="mx-auto max-w-[1200px] px-5 py-5">
      <header class="mb-4 flex items-center gap-3">
        <div class="grid h-10 w-10 place-items-center rounded-xl border border-cyan-400/20 bg-cyan-400/10 text-cyan-300">
          <span class="text-lg font-bold">A</span>
        </div>
        <div class="mr-auto">
          <h1 class="text-lg font-semibold text-white">AppWarden</h1>
          <p class="text-xs text-slate-500">{{ status }}</p>
        </div>
        <input
          ref="searchInput"
          v-model="search"
          class="w-72 rounded-lg border border-white/10 bg-white/[0.04] px-3 py-2 text-sm outline-none focus:border-cyan-400/50"
          placeholder="搜索应用或发布者"
        />
        <button class="rounded-lg border border-white/10 px-3 py-2 text-sm hover:bg-white/5" @click="settingsOpen = !settingsOpen">
          快捷键
        </button>
        <button class="rounded-lg border border-white/10 px-3 py-2 text-sm hover:bg-white/5" :disabled="busy" @click="refresh">
          刷新
        </button>
      </header>

      <section v-if="settingsOpen" class="mb-4 rounded-xl border border-cyan-400/20 bg-cyan-400/[0.04] p-4">
        <div class="flex items-start justify-between gap-4">
          <div>
            <h2 class="text-sm font-semibold text-white">全局快捷键</h2>
            <p class="mt-1 text-xs text-slate-500">呼出或隐藏 AppWarden，不监听其他按键或输入内容。</p>
          </div>
          <button class="text-xs text-slate-500 hover:text-slate-300" @click="settingsOpen = false">关闭</button>
        </div>

        <div class="mt-4 flex flex-wrap items-center gap-2">
          <button
            class="min-w-32 rounded-lg border px-3 py-2 text-sm"
            :class="recordingShortcut ? 'border-cyan-300 bg-cyan-400/10 text-cyan-300' : 'border-white/10 bg-white/[0.04] text-white'"
            @click="recordingShortcut = true"
          >
            {{ recordingShortcut ? '请按下组合键…' : shortcutDisplay }}
          </button>
          <button class="rounded-lg border border-white/10 px-3 py-2 text-xs text-slate-300 hover:bg-white/5" @click="saveShortcut('Super+Y')">
            恢复默认（Win+Y）
          </button>
        </div>

        <div v-if="!shortcutStatus.toLowerCase().includes('已注册') && shortcutStatus" class="mt-3 rounded-lg border border-amber-400/20 bg-amber-400/[0.05] px-3 py-2 text-xs text-amber-200">
          {{ shortcutStatus }}
        </div>
        <p v-else class="mt-3 text-xs" :class="shortcutStatus ? 'text-emerald-300' : 'text-slate-500'">
          {{ shortcutStatus || '正在检查快捷键状态…' }}
        </p>

        <div class="mt-3 flex flex-wrap gap-2">
          <span class="py-2 text-xs text-slate-500">推荐快捷键：</span>
          <button
            v-for="item in recommendedShortcuts"
            :key="item"
            class="rounded-lg border border-white/10 px-3 py-2 text-xs text-slate-300 hover:bg-white/5"
            @click="saveShortcut(item)"
          >
            {{ item }}
          </button>
        </div>

        <label class="mt-4 flex items-center gap-2 text-xs text-slate-300">
          <input v-model="hideOnBlur" type="checkbox" class="accent-cyan-400" @change="toggleHideOnBlur" />
          失焦自动隐藏
        </label>
      </section>

      <section
        class="mb-4 rounded-xl border border-dashed px-5 py-4 text-center transition"
        :class="dragActive ? 'border-cyan-300 bg-cyan-400/10' : 'border-white/10 bg-white/[0.025]'"
        @dragenter.prevent="dragActive = true"
        @dragleave.prevent="dragActive = false"
        @dragover.prevent
      >
        <div class="text-sm font-medium" :class="dragActive ? 'text-cyan-300' : 'text-slate-300'">
          将 .lnk 或 .exe 拖到这里锁定
        </div>
        <div class="mt-1 text-xs text-slate-500">拖入后会解析目标程序并保存到本地锁定列表</div>
      </section>

      <div class="grid gap-4" :class="residuals.length ? 'lg:grid-cols-[minmax(0,1fr)_340px]' : ''">
        <section class="overflow-hidden rounded-xl border border-white/[0.08] bg-white/[0.025]">
          <div class="max-h-[430px] overflow-y-auto">
            <article
              v-for="app in filteredApps"
              :key="app.id"
              class="flex items-center gap-3 border-b border-white/[0.06] px-4 py-3 last:border-0"
            >
              <div class="grid h-10 w-10 shrink-0 place-items-center rounded-lg border border-white/10 bg-white/[0.04] text-sm font-bold text-slate-300">
                {{ app.name.slice(0, 1).toUpperCase() }}
              </div>
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-2">
                  <h2 class="truncate text-sm font-medium text-white">{{ app.name }}</h2>
                  <span v-if="app.isLocked" class="rounded bg-cyan-400/10 px-1.5 py-0.5 text-[10px] text-cyan-300">已锁定</span>
                  <span class="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] text-slate-400">
                    {{ app.source === 'manual' ? '手动' : '注册表' }}
                  </span>
                </div>
                <p class="mt-1 truncate text-xs text-slate-500">
                  {{ app.publisher || '未知发布者' }} · {{ formatSize(app.sizeKb) }}
                </p>
              </div>
              <div class="flex shrink-0 gap-1.5">
                <button class="rounded-md px-2 py-1.5 text-xs text-slate-300 hover:bg-white/[0.06]" :disabled="busy" @click="normalUninstall(app)">卸载</button>
                <button class="rounded-md px-2 py-1.5 text-xs text-red-300 hover:bg-red-400/10" :disabled="busy" @click="forceUninstall(app)">强制卸载</button>
                <button class="rounded-md px-2 py-1.5 text-xs text-slate-400 hover:bg-white/[0.06]" @click="openLocation(app)">位置</button>
                <button v-if="app.isLocked" class="rounded-md px-2 py-1.5 text-xs text-slate-500 hover:bg-white/[0.06]" @click="unlock(app)">解除锁定</button>
              </div>
            </article>
            <div v-if="!filteredApps.length" class="py-16 text-center text-sm text-slate-500">没有匹配的应用</div>
          </div>
        </section>

        <aside v-if="residuals.length" class="rounded-xl border border-white/[0.08] bg-white/[0.025] p-3">
          <div class="mb-3 flex items-center justify-between">
            <h2 class="text-sm font-semibold text-white">残留清理</h2>
            <button class="rounded-md bg-red-500/15 px-2 py-1 text-xs text-red-300" :disabled="busy" @click="cleanup">清理已选</button>
          </div>
          <label v-for="item in residuals" :key="item.path" class="mb-2 flex gap-2 rounded-lg px-2 py-2 hover:bg-white/[0.03]">
            <input v-model="item.selected" type="checkbox" class="mt-0.5 accent-cyan-400" />
            <div class="min-w-0">
              <p class="text-xs text-slate-300">{{ item.description }}</p>
              <p class="mt-0.5 truncate text-[11px] text-slate-500">{{ item.path }}</p>
            </div>
          </label>
        </aside>
      </div>

      <section v-if="logs.length" class="mt-4 rounded-xl border border-white/[0.08] bg-black/20 p-3">
        <h2 class="mb-2 text-xs font-semibold uppercase tracking-wide text-slate-500">操作日志</h2>
        <div class="max-h-28 overflow-y-auto font-mono text-[11px] leading-5 text-slate-400">
          <div v-for="(line, index) in logs.slice(-50)" :key="index">{{ line }}</div>
        </div>
      </section>
    </div>
  </main>
</template>
