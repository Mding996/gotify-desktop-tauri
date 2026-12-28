<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import {
    api,
    appColor,
    customAppIconUrl,
    formatFullDateTime,
    formatMessageListDate,
    highlightTextParts
  } from './lib/api';
  import { extractOtp } from './lib/otp';
  import type { AppSettings, ApplicationDto, MessageDto, ServerDto, StorageStatsDto } from './lib/types';
  import AddServerModal from './lib/components/AddServerModal.svelte';
  import ComposePopup from './lib/components/ComposePopup.svelte';
  import MessageDetail from './lib/components/MessageDetail.svelte';
  import ManagePane from './lib/components/ManagePane.svelte';
  import SettingsPane from './lib/components/SettingsPane.svelte';
  import SyncHistoryModal from './lib/components/SyncHistoryModal.svelte';
  import ClearMessagesModal from './lib/components/ClearMessagesModal.svelte';
  import gotifyLogo from './assets/gotify-logo.png';

  let servers = $state<ServerDto[]>([]);
  let apps = $state<ApplicationDto[]>([]);
  let messages = $state<MessageDto[]>([]);
  let settings = $state<AppSettings>({
    globalMinPriority: 4,
    closeToTray: true,
    autoStart: false,
    silentStart: true,
    theme: 'system',
    notificationsPaused: false,
    alwaysPopupOtp: true,
    notificationSound: false,
    fontSize: 'normal',
    autoMarkReadOnOtpCopy: true,
    muteKeywords: [],
    muteKeywordsMarkRead: false,
    dndEnabled: false,
    dndStart: '23:00',
    dndEnd: '07:30',
    dndAllowOtp: true
  });
  let stats = $state<StorageStatsDto>({ totalMessages: 0, unreadMessages: 0, dbSizeBytes: 0 });

  let totalUnread = $state(0);
  let serverUnreadMap = $state<Record<string, number>>({});
  let appUnreadMap = $state<Record<string, number>>({});

  let selectedServerId = $state<string>('all');
  let selectedAppId = $state<string>('all');
  let rightView = $state<'detail' | 'manage' | 'settings'>('detail');
  let filterMode = $state<'all' | 'unread' | 'high' | 'starred'>('all');
  let timeRange = $state<'all' | 'today' | '24h' | '7d' | 'custom'>('all');
  let customStartDate = $state('');
  let customEndDate = $state('');
  let searchQuery = $state('');
  let selectedMessageId = $state<number | null>(null);
  let syncHistoryOpen = $state(false);
  let clearMessagesOpen = $state(false);
  let clearModalTab = $state<'local' | 'server'>('local');
  let copiedOtpMsgId = $state<number | null>(null);

  const PAGE_SIZE = 100;
  let hasMore = $state(false);
  let loadingMore = $state(false);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let listScrollEl = $state<HTMLDivElement | null>(null);

  const LIST_WIDTH_STORAGE_KEY = 'gotify_list_pane_width';
  const DEFAULT_LIST_WIDTH = 400;
  const MIN_LIST_WIDTH = 280;
  const MAX_LIST_WIDTH = 720;
  const MIN_RIGHT_PANE_WIDTH = 360;

  function loadInitialListWidth(): number {
    if (typeof localStorage === 'undefined') return DEFAULT_LIST_WIDTH;
    const raw = Number(localStorage.getItem(LIST_WIDTH_STORAGE_KEY));
    if (!Number.isFinite(raw) || raw <= 0) return DEFAULT_LIST_WIDTH;
    return Math.min(MAX_LIST_WIDTH, Math.max(MIN_LIST_WIDTH, Math.round(raw)));
  }

  let listPaneWidth = $state(loadInitialListWidth());
  let contentAreaEl = $state<HTMLDivElement | null>(null);
  let isResizingList = $state(false);
  let cleanupResizeListeners: (() => void) | null = null;

  function startResizeList(e: PointerEvent) {
    if (e.button !== 0 || !contentAreaEl) return;
    e.preventDefault();
    const startX = e.clientX;
    const startWidth = listPaneWidth;
    const availableWidth = contentAreaEl.getBoundingClientRect().width;
    const dynamicMax = Math.max(
      MIN_LIST_WIDTH,
      Math.min(MAX_LIST_WIDTH, Math.floor(availableWidth - MIN_RIGHT_PANE_WIDTH))
    );

    isResizingList = true;
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';

    const onMove = (ev: PointerEvent) => {
      const next = Math.round(startWidth + (ev.clientX - startX));
      listPaneWidth = Math.min(dynamicMax, Math.max(MIN_LIST_WIDTH, next));
    };

    const stop = () => {
      isResizingList = false;
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', stop);
      window.removeEventListener('pointercancel', stop);
      cleanupResizeListeners = null;
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem(LIST_WIDTH_STORAGE_KEY, String(listPaneWidth));
      }
    };

    cleanupResizeListeners = stop;
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', stop);
    window.addEventListener('pointercancel', stop);
  }

  function resetListWidth() {
    listPaneWidth = DEFAULT_LIST_WIDTH;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(LIST_WIDTH_STORAGE_KEY, String(DEFAULT_LIST_WIDTH));
    }
  }

  let sidebarCollapsed = $state(
    typeof localStorage !== 'undefined' && localStorage.getItem('gotify_sidebar_collapsed') === '1'
  );
  function toggleSidebar() {
    sidebarCollapsed = !sidebarCollapsed;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('gotify_sidebar_collapsed', sidebarCollapsed ? '1' : '0');
    }
  }
  let addServerOpen = $state(false);
  let composeOpen = $state(false);
  let isMaximized = $state(false);

  interface ToastItem {
    id: number;
    title: string;
    body: string;
    isError: boolean;
  }
  let toasts = $state<ToastItem[]>([]);

  function notifyToast(title: string, body: string, isError = false) {
    const id = Date.now() + Math.random();
    toasts = [...toasts, { id, title, body, isError }];
    setTimeout(() => {
      toasts = toasts.filter((t) => t.id !== id);
    }, 3600);
  }

  function applyTheme(theme: 'system' | 'light' | 'dark') {
    if (theme === 'system') {
      document.documentElement.removeAttribute('data-theme');
    } else {
      document.documentElement.setAttribute('data-theme', theme);
    }
  }

  function applyFontSize(fontSize?: 'compact' | 'normal' | 'comfortable') {
    const val = fontSize ?? 'normal';
    document.documentElement.setAttribute('data-font-size', val);
  }

  function computeTimeBounds(): { startTs?: number; endTs?: number } {
    const now = new Date();
    if (timeRange === 'today') {
      return { startTs: new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() };
    }
    if (timeRange === '24h') {
      return { startTs: Date.now() - 24 * 3600 * 1000 };
    }
    if (timeRange === '7d') {
      return { startTs: Date.now() - 7 * 24 * 3600 * 1000 };
    }
    if (timeRange === 'custom') {
      const bounds: { startTs?: number; endTs?: number } = {};
      if (customStartDate) {
        const [y, m, d] = customStartDate.split('-').map(Number);
        bounds.startTs = new Date(y, m - 1, d, 0, 0, 0, 0).getTime();
      }
      if (customEndDate) {
        const [y, m, d] = customEndDate.split('-').map(Number);
        bounds.endTs = new Date(y, m - 1, d, 23, 59, 59, 999).getTime();
      }
      return bounds;
    }
    return {};
  }

  let visibleApps = $derived(
    selectedServerId === 'all' ? apps : apps.filter((a) => a.serverId === selectedServerId)
  );

  let selectedMessage = $derived(
    messages.find((m) => m.id === selectedMessageId) ?? null
  );

  let managedServer = $derived(
    servers.find((s) => s.id === selectedServerId) ?? servers[0] ?? null
  );

  async function refreshMessages(preserveLoaded = false) {
    const { startTs, endTs } = computeTimeBounds();
    const targetLimit = preserveLoaded ? Math.max(PAGE_SIZE, messages.length) : PAGE_SIZE;
    const batch = await api.queryMessages({
      serverId: selectedServerId,
      appId: selectedAppId,
      filter: filterMode,
      search: searchQuery,
      startTs,
      endTs,
      limit: targetLimit + 1,
      offset: 0
    });
    hasMore = batch.length > targetLimit;
    messages = batch.slice(0, targetLimit);
    if (selectedMessageId === null || !messages.some((m) => m.id === selectedMessageId)) {
      selectedMessageId = messages[0]?.id ?? null;
    }
  }

  async function loadMoreMessages() {
    if (!hasMore || loadingMore) return;
    loadingMore = true;
    try {
      const { startTs, endTs } = computeTimeBounds();
      const batch = await api.queryMessages({
        serverId: selectedServerId,
        appId: selectedAppId,
        filter: filterMode,
        search: searchQuery,
        startTs,
        endTs,
        limit: PAGE_SIZE + 1,
        offset: messages.length
      });
      hasMore = batch.length > PAGE_SIZE;
      const slice = batch.slice(0, PAGE_SIZE);
      const seen = new Set(messages.map((m) => m.id));
      messages = [...messages, ...slice.filter((m) => !seen.has(m.id))];
    } finally {
      loadingMore = false;
    }
  }

  function handleMessageListScroll(e: Event) {
    if (!hasMore || loadingMore) return;
    const el = e.currentTarget as HTMLDivElement;
    if (el.scrollHeight - el.scrollTop - el.clientHeight < 120) {
      loadMoreMessages();
    }
  }

  async function refreshCountsAndStats() {
    const [total, bySrv, byApp] = await api.getUnreadCounts();
    totalUnread = total;
    serverUnreadMap = Object.fromEntries(bySrv);
    appUnreadMap = Object.fromEntries(byApp);
    stats = await api.getStorageStats();
  }

  async function refreshAll() {
    const [srvList, appList, cfg] = await Promise.all([
      api.listServers(),
      api.listApplications(),
      api.getSettings()
    ]);
    servers = srvList;
    apps = appList;
    settings = cfg;
    applyTheme(cfg.theme);
    applyFontSize(cfg.fontSize);
    await Promise.all([refreshMessages(), refreshCountsAndStats()]);
  }

  async function selectMessage(msg: MessageDto) {
    selectedMessageId = msg.id;
    rightView = 'detail';
    if (!msg.isRead) {
      msg.isRead = true;
      await api.setMessageRead(msg.id, true);
      await refreshCountsAndStats();
    }
  }

  async function focusMessageById(messageId: number) {
    selectedServerId = 'all';
    selectedAppId = 'all';
    filterMode = 'all';
    timeRange = 'all';
    searchQuery = '';
    selectedMessageId = messageId;
    rightView = 'detail';
    await api.setMessageRead(messageId, true);
    await Promise.all([refreshMessages(), refreshCountsAndStats()]);
  }

  async function handleCopyListOtp(e: MouseEvent, msgId: number, code: string) {
    e.stopPropagation();
    await api.copyToClipboard(code);
    copiedOtpMsgId = msgId;
    if (settings.autoMarkReadOnOtpCopy) {
      const target = messages.find((m) => m.id === msgId);
      if (target && !target.isRead) {
        target.isRead = true;
        await api.setMessageRead(msgId, true).catch(() => {});
        await refreshCountsAndStats();
      }
    }
    notifyToast('已复制验证码', `验证码 ${code} 已复制到剪贴板`);
    setTimeout(() => {
      if (copiedOtpMsgId === msgId) copiedOtpMsgId = null;
    }, 2000);
  }

  async function handleToggleRead(msg: MessageDto) {
    const next = !msg.isRead;
    await api.setMessageRead(msg.id, next);
    msg.isRead = next;
    await refreshCountsAndStats();
  }

  async function handleToggleStar(msg: MessageDto, e?: MouseEvent) {
    e?.stopPropagation();
    const next = !msg.isStarred;
    await api.setMessageStarred(msg.id, next);
    msg.isStarred = next;
    if (filterMode === 'starred' && !next) {
      messages = messages.filter((m) => m.id !== msg.id);
      if (selectedMessageId === msg.id) {
        selectedMessageId = messages[0]?.id ?? null;
      }
    }
  }

  function handleGlobalKeydown(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    const target = e.target as HTMLElement | null;
    const isInputFocused =
      target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA' || target?.tagName === 'SELECT';

    if (mod && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      searchInputEl?.focus();
      searchInputEl?.select();
      return;
    }

    if (mod && e.key.toLowerCase() === 'n') {
      if (!addServerOpen && !syncHistoryOpen && !clearMessagesOpen && servers.length > 0) {
        e.preventDefault();
        composeOpen = true;
      }
      return;
    }

    if (e.key === 'Escape' && target === searchInputEl) {
      if (searchQuery) {
        searchQuery = '';
        refreshMessages();
      } else {
        searchInputEl?.blur();
      }
      return;
    }

    if (
      (e.key === 'ArrowDown' || e.key === 'ArrowUp') &&
      !isInputFocused &&
      !addServerOpen &&
      !composeOpen &&
      !syncHistoryOpen &&
      !clearMessagesOpen &&
      messages.length > 0
    ) {
      e.preventDefault();
      const idx = messages.findIndex((m) => m.id === selectedMessageId);
      const nextIdx =
        idx === -1
          ? 0
          : e.key === 'ArrowDown'
            ? Math.min(messages.length - 1, idx + 1)
            : Math.max(0, idx - 1);
      const nextMsg = messages[nextIdx];
      if (nextMsg) {
        selectMessage(nextMsg);
        const card = listScrollEl?.querySelector<HTMLElement>(`[data-msg-id="${nextMsg.id}"]`);
        card?.scrollIntoView({ block: 'nearest' });
      }
    }
  }

  async function handleMarkAllRead() {
    await api.markAllRead(selectedServerId, selectedAppId);
    await refreshMessages();
    await refreshCountsAndStats();
    notifyToast('已全部标为已读', '当前视图下的未读消息已清零');
  }

  async function handleToggleMute() {
    const next = { ...settings, notificationsPaused: !settings.notificationsPaused };
    await api.saveSettings(next);
    settings = next;
    notifyToast(
      next.notificationsPaused ? '通知已暂停' : '通知已开启',
      next.notificationsPaused ? '消息将继续静默入库' : '达到优先级的消息将弹出系统通知'
    );
  }

  async function handleMinimize() {
    await getCurrentWindow().minimize();
  }

  async function handleToggleMaximize() {
    const win = getCurrentWindow();
    await win.toggleMaximize();
    isMaximized = await win.isMaximized();
  }

  async function handleCloseWindow() {
    await getCurrentWindow().close();
  }

  onMount(() => {
    const appWindow = getCurrentWindow();

    (async () => {
      try {
        const [maxState] = await Promise.all([
          appWindow.isMaximized().catch(() => false),
          refreshAll()
        ]);
        isMaximized = maxState;
        const pendingId = await api.takePendingSelectMessage();
        if (pendingId !== null) {
          await focusMessageById(pendingId);
        }
      } finally {
        await tick();
        await new Promise<void>((resolve) => setTimeout(resolve, 16));
        await api.showMainWindow().catch(() => {});
      }
    })();

    const unlisteners: (() => void)[] = [];
    appWindow
      .onResized(async () => {
        isMaximized = await appWindow.isMaximized();
      })
      .then((u) => unlisteners.push(u));

    api.onMessage(async () => {
      await Promise.all([refreshMessages(true), refreshCountsAndStats()]);
    }).then((u) => unlisteners.push(u));

    api.onServerStatus((ev) => {
      servers = servers.map((s) =>
        s.id === ev.serverId
          ? { ...s, status: ev.status as ServerDto['status'], lastError: ev.lastError }
          : s
      );
    }).then((u) => unlisteners.push(u));

    api.onSync(async () => {
      await Promise.all([refreshMessages(true), refreshCountsAndStats()]);
    }).then((u) => unlisteners.push(u));

    api.onSelectMessage(async (id) => {
      await focusMessageById(id);
    }).then((u) => unlisteners.push(u));

    api.onSettingsChanged((next) => {
      settings = next;
      applyTheme(next.theme);
      applyFontSize(next.fontSize);
    }).then((u) => unlisteners.push(u));

    api.onMessageRead(async ([id, isRead]) => {
      const target = messages.find((m) => m.id === id);
      if (target) {
        target.isRead = isRead;
      }
      if (filterMode === 'unread' && isRead) {
        messages = messages.filter((m) => m.id !== id);
      }
      await refreshCountsAndStats();
    }).then((u) => unlisteners.push(u));

    api.onAppsUpdated(async () => {
      apps = await api.listApplications();
      await Promise.all([refreshMessages(true), refreshCountsAndStats()]);
    }).then((u) => unlisteners.push(u));

    return () => {
      cleanupResizeListeners?.();
      unlisteners.forEach((fn) => fn());
    };
  });
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

<div class={`h-screen flex flex-col overflow-hidden bg-[var(--bg)] text-[var(--fg)] ${isMaximized ? '' : 'border border-[var(--border)]'}`}>
  <!-- 一体化自定义标题栏 -->
  <header
    data-tauri-drag-region
    class="h-11 pl-2.5 bg-[var(--sidebar)] border-b border-[var(--border)] flex items-center justify-between gap-2 shrink-0 select-none"
  >
    <div data-tauri-drag-region class="flex items-center gap-2 shrink-0">
      <button
        type="button"
        title="折叠/展开左栏"
        onclick={toggleSidebar}
        class="p-1.5 rounded-md hover:bg-[var(--accent)] text-[var(--muted)] hover:text-[var(--fg)] transition"
      >
        <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M3 6h18M3 12h18M3 18h18" />
        </svg>
      </button>
      <img src={gotifyLogo} alt="Gotify Logo" class="w-6 h-6 object-contain pointer-events-none" />
      <span class="font-semibold text-[15px] pointer-events-none">Gotify Desktop</span>
    </div>

    <!-- 中间可拖动区域（支持双击最大化/还原） -->
    <div data-tauri-drag-region class="flex-1 h-full"></div>

    <div class="flex items-center h-full shrink-0">
      <button
        type="button"
        onclick={handleToggleMute}
        class="mr-2 text-xs px-2.5 py-1 rounded-md bg-[var(--card)] border border-[var(--border)] hover:bg-[var(--accent)] transition flex items-center gap-1.5"
      >
        <span class={`w-2 h-2 rounded-full ${settings.notificationsPaused ? 'bg-[var(--warning)]' : 'bg-[var(--success)]'}`}></span>
        <span>{settings.notificationsPaused ? '通知已暂停' : '通知开启'}</span>
      </button>

      <div class="flex items-center h-full">
        <button
          type="button"
          title="最小化"
          onclick={handleMinimize}
          class="w-11 h-full flex items-center justify-center text-[var(--muted)] hover:text-[var(--fg)] hover:bg-[var(--accent)] transition"
        >
          <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M5 12h14" />
          </svg>
        </button>
        <button
          type="button"
          title={isMaximized ? '向下还原' : '最大化'}
          onclick={handleToggleMaximize}
          class="w-11 h-full flex items-center justify-center text-[var(--muted)] hover:text-[var(--fg)] hover:bg-[var(--accent)] transition"
        >
          {#if isMaximized}
            <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
              <rect x="5" y="8" width="11" height="11" rx="1" />
              <path d="M8 8V6a1 1 0 0 1 1-1h9a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-2" />
            </svg>
          {:else}
            <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
              <rect x="5" y="5" width="14" height="14" rx="1.5" />
            </svg>
          {/if}
        </button>
        <button
          type="button"
          title={settings.closeToTray ? '最小化到托盘' : '关闭窗口'}
          onclick={handleCloseWindow}
          class="w-11 h-full flex items-center justify-center text-[var(--muted)] hover:bg-[#e81123] hover:text-white transition"
        >
          <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M18 6 6 18M6 6l12 12" />
          </svg>
        </button>
      </div>
    </div>
  </header>

  <!-- Gmail 三段式主体 -->
  <main class="flex-1 flex min-h-0 overflow-hidden">
    <!-- 第一段：左栏 -->
    <aside
      class={`bg-[var(--sidebar)] border-r border-[var(--border)] flex flex-col shrink-0 transition-all duration-200 overflow-hidden ${
        sidebarCollapsed ? 'w-0 border-r-0' : 'w-68'
      }`}
    >
      <div class="p-3.5">
        <button
          type="button"
          onclick={() => (composeOpen = true)}
          class="w-full py-2.5 px-4 rounded-xl bg-[var(--primary)] text-[var(--primary-fg)] font-medium text-[15px] shadow-sm hover:opacity-95 transition flex items-center justify-center gap-2"
        >
          <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
            <path d="M12 5v14M5 12h14" />
          </svg>
          <span>发送消息</span>
        </button>
      </div>

      <div class="flex-1 overflow-y-auto thin-scroll px-2.5 space-y-5 pb-3">
        <!-- 服务器列表 -->
        <div>
          <div class="px-2 py-1 flex items-center justify-between text-sm font-medium text-[var(--muted)]">
            <span>服务器 ({servers.length})</span>
            <button type="button" onclick={() => (addServerOpen = true)} class="text-sm text-[var(--link)] hover:underline">
              + 添加
            </button>
          </div>
          <div class="space-y-1 mt-1">
            <button
              type="button"
              onclick={async () => {
                selectedServerId = 'all';
                selectedAppId = 'all';
                if (rightView === 'manage') rightView = 'detail';
                await refreshMessages();
              }}
              class={`w-full px-3 py-2 rounded-lg text-sm flex items-center justify-between transition ${
                selectedServerId === 'all' ? 'bg-[var(--accent)] font-semibold' : 'hover:bg-[var(--hover)]'
              }`}
            >
              <span class="flex items-center gap-2">
                <svg class="w-4 h-4 text-[var(--primary)] shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                  <rect x="3" y="4" width="18" height="6" rx="1.5" />
                  <rect x="3" y="14" width="18" height="6" rx="1.5" />
                </svg>
                <span>全部服务器</span>
              </span>
              {#if totalUnread > 0}
                <span class="px-2 py-0.5 text-xs rounded-full bg-[var(--primary)] text-[var(--primary-fg)] tabular-nums">{totalUnread}</span>
              {/if}
            </button>

            {#each servers as s}
              <button
                type="button"
                title={s.lastError ? `${s.url} (${s.lastError})` : s.url}
                onclick={async () => {
                  selectedServerId = s.id;
                  selectedAppId = 'all';
                  await refreshMessages();
                }}
                class={`w-full px-3 py-2 rounded-lg text-sm flex items-center justify-between transition ${
                  selectedServerId === s.id ? 'bg-[var(--accent)] font-semibold' : 'hover:bg-[var(--hover)]'
                }`}
              >
                <span class="flex items-center gap-2 min-w-0">
                  <span
                    class={`w-2.5 h-2.5 rounded-full shrink-0 ${
                      s.status === 'online'
                        ? 'bg-[var(--success)]'
                        : s.status === 'error'
                          ? 'bg-[var(--error)]'
                          : s.status === 'disabled'
                            ? 'bg-[var(--muted)]'
                            : 'bg-[var(--warning)]'
                    }`}
                  ></span>
                  <span class="truncate">{s.name}</span>
                </span>
                <span class="flex items-center gap-1.5 shrink-0">
                  {#if s.authMode === 'token'}
                    <span class="px-1.5 text-xs rounded bg-[var(--card)] border border-[var(--border)] text-[var(--muted)]">Token</span>
                  {/if}
                  {#if (serverUnreadMap[s.id] ?? 0) > 0}
                    <span class="px-2 py-0.5 text-xs rounded-full bg-[var(--primary)] text-[var(--primary-fg)]">
                      {serverUnreadMap[s.id]}
                    </span>
                  {/if}
                </span>
              </button>
            {/each}
          </div>
        </div>

        <!-- 应用频道列表 -->
        <div>
          <div class="px-2 py-1 text-sm font-medium text-[var(--muted)]">
            {selectedServerId === 'all' ? '全部应用频道' : '当前服务器应用'}
          </div>
          <div class="space-y-1 mt-1">
            <button
              type="button"
              onclick={async () => {
                selectedAppId = 'all';
                rightView = 'detail';
                await refreshMessages();
              }}
              class={`w-full px-3 py-2 rounded-lg text-sm flex items-center justify-between transition ${
                selectedAppId === 'all' ? 'bg-[var(--accent)] font-semibold' : 'hover:bg-[var(--hover)]'
              }`}
            >
              <span>全部应用</span>
            </button>

            {#each visibleApps as app}
              {@const appIcon = customAppIconUrl(app)}
              <button
                type="button"
                onclick={async () => {
                  selectedAppId = app.id;
                  rightView = 'detail';
                  await refreshMessages();
                }}
                class={`w-full px-3 py-2 rounded-lg text-sm flex items-center justify-between transition ${
                  selectedAppId === app.id ? 'bg-[var(--accent)] font-semibold' : 'hover:bg-[var(--hover)]'
                }`}
              >
                <span class="flex items-center gap-2 min-w-0">
                  {#if appIcon}
                    <img src={appIcon} alt={app.name} class="w-5 h-5 rounded object-cover shrink-0" />
                  {:else}
                    <span
                      class="w-5 h-5 rounded text-white text-xs font-bold flex items-center justify-center shrink-0"
                      style={`background:${appColor(app.remoteId, app.name)}`}
                    >
                      {app.name.slice(0, 1).toUpperCase()}
                    </span>
                  {/if}
                  <span class="truncate">{app.name}</span>
                </span>
                {#if (appUnreadMap[app.id] ?? 0) > 0}
                  <span class="text-sm text-[var(--primary)] font-semibold tabular-nums">{appUnreadMap[app.id]}</span>
                {/if}
              </button>
            {/each}
          </div>
        </div>
      </div>

      <div class="p-2.5 border-t border-[var(--border)] space-y-1">
        <button
          type="button"
          onclick={() => (rightView = 'manage')}
          class={`w-full px-3 py-2 rounded-lg text-sm flex items-center gap-2.5 transition text-left ${
            rightView === 'manage' ? 'bg-[var(--accent)] font-semibold' : 'hover:bg-[var(--hover)]'
          }`}
        >
          <svg class="w-4 h-4 text-[var(--muted)] shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <rect x="3" y="3" width="7" height="7" rx="1.5" />
            <rect x="14" y="3" width="7" height="7" rx="1.5" />
            <rect x="3" y="14" width="7" height="7" rx="1.5" />
            <rect x="14" y="14" width="7" height="7" rx="1.5" />
          </svg>
          <span>应用与客户端管理</span>
        </button>
        <button
          type="button"
          onclick={() => (rightView = 'settings')}
          class={`w-full px-3 py-2 rounded-lg text-sm flex items-center gap-2.5 transition text-left ${
            rightView === 'settings' ? 'bg-[var(--accent)] font-semibold' : 'hover:bg-[var(--hover)]'
          }`}
        >
          <svg class="w-4 h-4 text-[var(--muted)] shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
            <circle cx="12" cy="12" r="3" />
            <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.79 1.02 1.44 1.09H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" />
          </svg>
          <span>系统设置与存储</span>
        </button>
      </div>
    </aside>

    <!-- 第二段与第三段容器（支持左右拖拽调整宽度） -->
    <div bind:this={contentAreaEl} class="flex-1 flex min-w-0 min-h-0 overflow-hidden">
      <!-- 第二段：中栏（消息列表） -->
      <section
        style={`width: ${listPaneWidth}px; max-width: calc(100% - ${MIN_RIGHT_PANE_WIDTH}px);`}
        class="bg-[var(--content)] flex flex-col shrink-0 min-h-0"
      >
      <div class="p-3.5 border-b border-[var(--border)] space-y-2.5">
        <div class="relative">
          <svg
            class="w-4 h-4 text-[var(--muted)] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
          >
            <circle cx="11" cy="11" r="8" />
            <path d="m21 21-4.3-4.3" />
          </svg>
          <input
            bind:this={searchInputEl}
            bind:value={searchQuery}
            oninput={() => refreshMessages()}
            type="text"
            placeholder="搜索标题 / 正文（Ctrl+F）..."
            class="w-full pl-9 pr-8 py-2 text-sm rounded-lg bg-[var(--card)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
          />
          {#if searchQuery}
            <button
              type="button"
              title="清空搜索"
              onclick={async () => {
                searchQuery = '';
                await refreshMessages();
                searchInputEl?.focus();
              }}
              class="absolute right-2 top-1/2 -translate-y-1/2 w-5 h-5 rounded-md flex items-center justify-center text-xs text-[var(--muted)] hover:text-[var(--fg)] hover:bg-[var(--hover)]"
            >
              ✕
            </button>
          {/if}
        </div>

        <!-- 状态筛选 -->
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-1.5 flex-wrap">
            {#each [
              { id: 'all', label: '全部' },
              { id: 'unread', label: '未读' },
              { id: 'high', label: '高优 ≥4' },
              { id: 'starred', label: '★ 标星' }
            ] as f}
              <button
                type="button"
                onclick={async () => {
                  filterMode = f.id as 'all' | 'unread' | 'high' | 'starred';
                  await refreshMessages();
                }}
                class={`text-sm px-2.5 py-1 rounded-md font-medium transition ${
                  filterMode === f.id
                    ? 'bg-[var(--primary)] text-[var(--primary-fg)]'
                    : 'bg-[var(--card)] border border-[var(--border)] text-[var(--muted)] hover:text-[var(--fg)]'
                }`}
              >
                {f.label}
              </button>
            {/each}
          </div>
          <button type="button" onclick={handleMarkAllRead} class="text-sm text-[var(--link)] hover:underline shrink-0">
            全部已读
          </button>
        </div>

        <!-- 时间范围筛选 -->
        <div class="space-y-2">
          <div class="flex items-center gap-1.5 flex-wrap">
            {#each [
              { id: 'all', label: '全部时间' },
              { id: 'today', label: '今天' },
              { id: '24h', label: '近24小时' },
              { id: '7d', label: '近7天' },
              { id: 'custom', label: '自定义' }
            ] as t}
              <button
                type="button"
                onclick={async () => {
                  timeRange = t.id as typeof timeRange;
                  await refreshMessages();
                }}
                class={`text-xs px-2 py-1 rounded-md transition ${
                  timeRange === t.id
                    ? 'bg-[var(--accent)] text-[var(--fg)] font-semibold border border-[var(--primary)]/50'
                    : 'bg-[var(--card)] border border-[var(--border)] text-[var(--muted)] hover:text-[var(--fg)]'
                }`}
              >
                {t.label}
              </button>
            {/each}
          </div>

          {#if timeRange === 'custom'}
            <div class="grid grid-cols-2 gap-2 text-xs">
              <label class="space-y-1">
                <span class="text-[var(--muted)] block">开始日期</span>
                <input
                  type="date"
                  bind:value={customStartDate}
                  onchange={() => refreshMessages()}
                  class="w-full px-2 py-1 rounded-md bg-[var(--card)] border border-[var(--border)]"
                />
              </label>
              <label class="space-y-1">
                <span class="text-[var(--muted)] block">结束日期</span>
                <input
                  type="date"
                  bind:value={customEndDate}
                  onchange={() => refreshMessages()}
                  class="w-full px-2 py-1 rounded-md bg-[var(--card)] border border-[var(--border)]"
                />
              </label>
            </div>
          {/if}
        </div>
      </div>

      <div
        bind:this={listScrollEl}
        onscroll={handleMessageListScroll}
        class="flex-1 overflow-y-auto thin-scroll divide-y divide-[var(--border)]"
      >
        {#if servers.length === 0}
          <div class="p-8 text-center space-y-3">
            <p class="text-sm text-[var(--muted)]">还没有接入任何 Gotify 服务器</p>
            <button
              type="button"
              onclick={() => (addServerOpen = true)}
              class="text-sm px-4 py-2 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium"
            >
              + 添加第一个服务器
            </button>
          </div>
        {:else if messages.length === 0}
          <div class="p-8 text-center space-y-3">
            <div class="w-10 h-10 mx-auto rounded-xl bg-[var(--sidebar)] border border-[var(--border)] flex items-center justify-center text-[var(--muted)]">
              <svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                <circle cx="11" cy="11" r="8" />
                <path d="m21 21-4.3-4.3" />
              </svg>
            </div>
            <div class="text-sm text-[var(--muted)]">当前筛选条件下暂无消息</div>
            {#if filterMode !== 'all' || timeRange !== 'all' || searchQuery || selectedServerId !== 'all' || selectedAppId !== 'all'}
              <button
                type="button"
                onclick={async () => {
                  selectedServerId = 'all';
                  selectedAppId = 'all';
                  filterMode = 'all';
                  timeRange = 'all';
                  searchQuery = '';
                  await refreshMessages();
                }}
                class="text-xs px-3 py-1.5 rounded-lg bg-[var(--sidebar)] border border-[var(--border)] hover:bg-[var(--hover)] transition"
              >
                清除全部筛选条件
              </button>
            {/if}
          </div>
        {:else}
          {#each messages as m}
            {@const app = apps.find((a) => a.id === m.appId || (a.serverId === m.serverId && a.remoteId === m.remoteAppId))}
            {@const appIcon = customAppIconUrl(app)}
            {@const appName = app?.name ?? `App #${m.remoteAppId}`}
            {@const appInitial = (app?.name ?? String(m.remoteAppId)).slice(0, 1).toUpperCase()}
            {@const otp = extractOtp(m.title, m.message)}
            {@const isSelected = rightView === 'detail' && selectedMessageId === m.id}
            {@const previewText = m.message.replace(/[#*`]/g, '')}
            <div
              data-msg-id={m.id}
              role="button"
              tabindex="0"
              onclick={() => selectMessage(m)}
              onkeydown={(e) => e.key === 'Enter' && selectMessage(m)}
              class={`p-3.5 cursor-pointer transition flex items-start gap-3 ${
                isSelected ? 'bg-[var(--accent)]' : 'hover:bg-[var(--hover)]'
              }`}
            >
              <div class="relative shrink-0 mt-0.5">
                {#if appIcon}
                  <img
                    src={appIcon}
                    alt={appName}
                    class="w-8 h-8 rounded-lg object-cover border border-[var(--border)]"
                  />
                {:else}
                  <div
                    class="w-8 h-8 rounded-lg text-white text-sm font-bold flex items-center justify-center"
                    style={`background:${appColor(m.remoteAppId, appName)}`}
                  >
                    {appInitial}
                  </div>
                {/if}
                {#if !m.isRead}
                  <span
                    class={`w-2.5 h-2.5 rounded-full bg-[var(--primary)] border-2 absolute -top-1 -right-1 ${
                      isSelected ? 'border-[var(--accent)]' : 'border-[var(--content)]'
                    }`}
                  ></span>
                {/if}
              </div>

              <div class="min-w-0 flex-1">
                <div class="flex items-center justify-between gap-2 mb-1">
                  <div class="flex items-center gap-1.5 min-w-0">
                    <span class="text-[13px] text-[var(--muted)] truncate">{appName}</span>
                    {#if m.direction === 'sent'}
                      <span class="text-xs px-1.5 rounded bg-[var(--card)] border border-[var(--border)] text-[var(--muted)]">已发</span>
                    {/if}
                  </div>
                  <div class="flex items-center gap-1 shrink-0">
                    <span
                      title={formatFullDateTime(m.createdAt)}
                      class="text-[13px] text-[var(--muted)] tabular-nums"
                    >
                      {formatMessageListDate(m.createdAt)}
                    </span>
                    <button
                      type="button"
                      title={m.isStarred ? '取消标星' : '标星收藏'}
                      onclick={(e) => handleToggleStar(m, e)}
                      class={`text-sm leading-none px-1 py-0.5 rounded hover:bg-[var(--card)] transition ${
                        m.isStarred ? 'text-[var(--warning)]' : 'text-[var(--muted)]/60 hover:text-[var(--fg)]'
                      }`}
                    >
                      {m.isStarred ? '★' : '☆'}
                    </button>
                  </div>
                </div>
                <div class="flex items-center justify-between gap-2">
                  <div class={`text-[15px] truncate min-w-0 ${m.isRead ? 'font-medium text-[var(--fg)]/80' : 'font-semibold text-[var(--fg)]'}`}>
                    {#each highlightTextParts(m.title || '(无标题)', searchQuery) as part}
                      {#if part.hit}
                        <mark class="rounded px-0.5 bg-[var(--mark-bg)] text-[var(--mark-fg)]">{part.text}</mark>
                      {:else}
                        {part.text}
                      {/if}
                    {/each}
                  </div>
                  <div class="flex items-center gap-2 shrink-0">
                    {#if otp}
                      <button
                        type="button"
                        title={`点击复制验证码 ${otp}`}
                        onclick={(e) => handleCopyListOtp(e, m.id, otp)}
                        class="text-xs px-2 py-0.5 rounded-md border border-[var(--primary)] text-[var(--primary)] hover:bg-[var(--primary)] hover:text-[var(--primary-fg)] transition font-medium"
                      >
                        {copiedOtpMsgId === m.id ? '✓ 已复制' : '复制验证码'}
                      </button>
                    {/if}
                    <span class="text-[13px] text-[var(--muted)] shrink-0">优先级 {m.priority}</span>
                  </div>
                </div>
                <div class="text-sm text-[var(--muted)] mt-1 line-clamp-2 leading-[1.45]">
                  {#each highlightTextParts(previewText, searchQuery) as part}
                    {#if part.hit}
                      <mark class="rounded px-0.5 bg-[var(--mark-bg)] text-[var(--mark-fg)]">{part.text}</mark>
                    {:else}
                      {part.text}
                    {/if}
                  {/each}
                </div>
              </div>
            </div>
          {/each}

          {#if hasMore}
            <div class="p-3 text-center">
              <button
                type="button"
                disabled={loadingMore}
                onclick={loadMoreMessages}
                class="text-xs px-4 py-1.5 rounded-lg bg-[var(--card)] border border-[var(--border)] text-[var(--link)] hover:bg-[var(--hover)] disabled:opacity-50"
              >
                {loadingMore ? '加载中...' : '加载更多历史消息'}
              </button>
            </div>
          {/if}
        {/if}
      </div>

      <div class="px-3.5 py-2.5 border-t border-[var(--border)] bg-[var(--sidebar)] text-xs text-[var(--muted)] flex items-center justify-between gap-2">
        <span class="tabular-nums">显示 {messages.length} / {stats.totalMessages} 条归档</span>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            disabled={servers.length === 0 && stats.totalMessages === 0}
            onclick={() => {
              clearModalTab = 'local';
              clearMessagesOpen = true;
            }}
            class="text-xs px-2.5 py-1 rounded-md bg-[var(--card)] border border-[var(--border)] text-[var(--error)] hover:bg-[var(--hover)] disabled:opacity-50 transition inline-flex items-center gap-1"
          >
            <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6" />
            </svg>
            <span>清空消息</span>
          </button>
          <button
            type="button"
            disabled={servers.length === 0}
            onclick={() => (syncHistoryOpen = true)}
            class="text-xs px-2.5 py-1 rounded-md bg-[var(--card)] border border-[var(--border)] text-[var(--link)] hover:bg-[var(--hover)] disabled:opacity-50 transition inline-flex items-center gap-1"
          >
            <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3" />
            </svg>
            <span>拉取历史消息</span>
          </button>
        </div>
      </div>
      </section>

      <!-- 可拖拽分隔条 -->
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="调整消息列表与详情宽度"
        title="左右拖拽调整列表宽度，双击恢复默认"
        onpointerdown={startResizeList}
        ondblclick={resetListWidth}
        class="w-1.5 -mx-[3px] z-10 relative cursor-col-resize shrink-0 group select-none flex justify-center"
      >
        <div
          class={`h-full transition-colors ${
            isResizingList
              ? 'w-[2px] bg-[var(--primary)]'
              : 'w-px bg-[var(--border)] group-hover:w-[2px] group-hover:bg-[var(--primary)]/80'
          }`}
        ></div>
      </div>

      <!-- 第三段：右栏 -->
      <section class="flex-1 bg-[var(--bg)] min-w-0 min-h-0 overflow-y-auto thin-scroll p-6">
      {#if rightView === 'manage'}
        <ManagePane
          server={managedServer}
          {apps}
          onRefresh={refreshAll}
          onServerDeleted={async () => {
            selectedServerId = 'all';
            selectedAppId = 'all';
            rightView = 'detail';
            await refreshAll();
          }}
          onOpenClearServer={(sid) => {
            selectedServerId = sid;
            clearModalTab = 'server';
            clearMessagesOpen = true;
          }}
          onNotify={notifyToast}
        />
      {:else if rightView === 'settings'}
        <SettingsPane
          {settings}
          {stats}
          onSettingsSaved={(next) => {
            settings = next;
            applyTheme(next.theme);
            applyFontSize(next.fontSize);
          }}
          onCleaned={refreshAll}
          onOpenClearModal={(tab) => {
            clearModalTab = tab;
            clearMessagesOpen = true;
          }}
          onNotify={notifyToast}
        />
      {:else}
        <MessageDetail
          message={selectedMessage}
          {servers}
          {apps}
          onToggleRead={handleToggleRead}
          onToggleStar={handleToggleStar}
          onDeleted={async () => {
            await Promise.all([refreshMessages(true), refreshCountsAndStats()]);
          }}
          onNotify={notifyToast}
        />
      {/if}
      </section>
    </div>
  </main>

  <ComposePopup
    open={composeOpen}
    {servers}
    {apps}
    defaultServerId={selectedServerId}
    defaultAppId={selectedAppId}
    onClose={() => (composeOpen = false)}
    onSent={async (sent) => {
      selectedMessageId = sent.id;
      rightView = 'detail';
      await Promise.all([refreshMessages(), refreshCountsAndStats()]);
    }}
    onNotify={notifyToast}
  />

  <AddServerModal
    open={addServerOpen}
    onClose={() => (addServerOpen = false)}
    onCreated={async (srv) => {
      selectedServerId = srv.id;
      selectedAppId = 'all';
      await refreshAll();
    }}
    onNotify={notifyToast}
  />

  <SyncHistoryModal
    open={syncHistoryOpen}
    {servers}
    {apps}
    defaultServerId={selectedServerId}
    defaultAppId={selectedAppId}
    onClose={() => (syncHistoryOpen = false)}
    onSynced={async (_res, targetServerId, targetAppId) => {
      selectedServerId = targetServerId;
      selectedAppId = targetAppId;
      await Promise.all([refreshMessages(), refreshCountsAndStats()]);
    }}
    onNotify={notifyToast}
  />

  <ClearMessagesModal
    open={clearMessagesOpen}
    initialTab={clearModalTab}
    {servers}
    {apps}
    defaultServerId={selectedServerId}
    defaultAppId={selectedAppId}
    onClose={() => (clearMessagesOpen = false)}
    onCleared={async () => {
      await Promise.all([refreshMessages(), refreshCountsAndStats()]);
    }}
    onNotify={notifyToast}
  />

  <!-- Toast 反馈提示 -->
  <div class="fixed top-14 right-4 z-50 space-y-2 w-80 pointer-events-none">
    {#each toasts as t (t.id)}
      <div
        class={`pointer-events-auto bg-[var(--card)] border ${
          t.isError ? 'border-[var(--error)]' : 'border-[var(--border)]'
        } rounded-xl p-3.5 shadow-xl`}
      >
        <div class="text-sm font-semibold">{t.title}</div>
        <div class="text-sm text-[var(--muted)] mt-0.5">{t.body}</div>
      </div>
    {/each}
  </div>
</div>
