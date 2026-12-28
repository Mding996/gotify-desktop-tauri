import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { openUrl } from '@tauri-apps/plugin-opener';
import { marked } from 'marked';
import DOMPurify from 'dompurify';
import type {
  AppSettings,
  ApplicationDto,
  ClearServerMessagesResult,
  ClientDto,
  CreateAppResult,
  MessageDto,
  ServerDto,
  ServerStatusEvent,
  StorageDirInspectDto,
  StoragePathInfoDto,
  StorageStatsDto,
  SyncHistoryResult,
  ToastQueueState
} from './types';

export const api = {
  listServers: () => invoke<ServerDto[]>('list_servers'),
  addServer: (req: {
    name: string;
    url: string;
    authMode: 'password' | 'token';
    username?: string;
    password?: string;
    clientToken?: string;
    allowInsecureTls: boolean;
  }) => invoke<ServerDto>('add_server', { req }),
  updateServer: (req: {
    id: string;
    name: string;
    enabled: boolean;
    minPriority: number | null;
    url?: string;
    allowInsecureTls?: boolean;
    authMode?: 'password' | 'token';
    username?: string;
    password?: string;
    clientToken?: string;
  }) => invoke<void>('update_server', { req }),
  reconnectServer: (serverId: string) => invoke<void>('reconnect_server', { serverId }),
  deleteServer: (serverId: string) => invoke<void>('delete_server', { serverId }),

  syncServerApps: (serverId: string) =>
    invoke<ApplicationDto[]>('sync_server_apps', { serverId }),
  listApplications: (serverId?: string) =>
    invoke<ApplicationDto[]>('list_applications', { serverId: serverId ?? null }),
  createApplication: (req: {
    serverId: string;
    name: string;
    description?: string;
    defaultPriority?: number;
  }) => invoke<CreateAppResult>('create_application', { req }),
  updateApplication: (req: {
    serverId: string;
    appId: string;
    name: string;
    description?: string;
    defaultPriority?: number;
    minPriority: number | null;
  }) => invoke<void>('update_application', { req }),
  deleteApplication: (serverId: string, appId: string) =>
    invoke<void>('delete_application', { serverId, appId }),
  uploadApplicationImage: (req: {
    serverId: string;
    appId: string;
    fileName: string;
    mimeType: string;
    dataBase64: string;
  }) => invoke<ApplicationDto>('upload_application_image', { req }),
  deleteApplicationImage: (serverId: string, appId: string) =>
    invoke<void>('delete_application_image', { serverId, appId }),
  regenerateApplicationToken: (req: {
    serverId: string;
    appId: string;
    username?: string;
    password: string;
  }) => invoke<string>('regenerate_application_token', { req }),
  setManualAppToken: (req: { serverId: string; appId: string; appToken: string }) =>
    invoke<void>('set_manual_app_token', { req }),
  revealAppToken: (serverId: string, appId: string) =>
    invoke<string>('reveal_app_token', { serverId, appId }),

  listClients: (serverId: string) => invoke<ClientDto[]>('list_clients', { serverId }),
  deleteClient: (serverId: string, clientId: number) =>
    invoke<void>('delete_client', { serverId, clientId }),

  queryMessages: (req: {
    serverId?: string;
    appId?: string;
    filter: 'all' | 'unread' | 'high' | 'starred';
    search?: string;
    startTs?: number;
    endTs?: number;
    limit?: number;
    offset?: number;
  }) => invoke<MessageDto[]>('query_messages', { req }),
  syncHistoryMessages: (req: {
    serverId?: string;
    appId?: string;
    startTs?: number;
    endTs?: number;
    maxMessages?: number;
  }) => invoke<SyncHistoryResult>('sync_history_messages', { req }),
  exportMessagesToFile: (req: {
    destPath: string;
    format: 'json' | 'csv';
    serverId?: string;
    appId?: string;
    filter: 'all' | 'unread' | 'high' | 'starred';
    search?: string;
    startTs?: number;
    endTs?: number;
  }) => invoke<number>('export_messages_to_file', { req }),
  backupDatabaseToFile: (destPath: string) =>
    invoke<number>('backup_database_to_file', { destPath }),
  copyToClipboard: (text: string) => invoke<void>('copy_to_clipboard', { text }),
  getToastQueue: () => invoke<ToastQueueState>('get_toast_queue'),
  dismissToastItem: (messageId: number) =>
    invoke<ToastQueueState>('dismiss_toast_item', { messageId }),
  dismissToast: () => invoke<void>('dismiss_toast'),
  sendTestNotification: () => invoke<void>('send_test_notification'),
  openMainWithMessage: (messageId: number) =>
    invoke<void>('open_main_with_message', { messageId }),
  showMainWindow: () => invoke<void>('show_main_window'),
  takePendingSelectMessage: () => invoke<number | null>('take_pending_select_message'),
  setMessageRead: (id: number, isRead: boolean) =>
    invoke<void>('set_message_read', { id, isRead }),
  setMessageStarred: (id: number, isStarred: boolean) =>
    invoke<void>('set_message_starred', { id, isStarred }),
  markAllRead: (serverId?: string, appId?: string) =>
    invoke<number>('mark_all_read', {
      serverId: serverId ?? null,
      appId: appId ?? null
    }),
  deleteMessage: (
    id: number,
    alsoDeleteRemote: boolean,
    serverPassword?: string,
    serverUsername?: string
  ) =>
    invoke<void>('delete_message', {
      id,
      alsoDeleteRemote,
      serverPassword: serverPassword ?? null,
      serverUsername: serverUsername ?? null
    }),
  cleanReadMessages: (serverId?: string) =>
    invoke<number>('clean_read_messages', { serverId: serverId ?? null }),
  previewClearLocalMessages: (req: {
    serverId?: string;
    appId?: string;
    startTs?: number;
    endTs?: number;
    onlyRead: boolean;
    skipStarred: boolean;
  }) => invoke<number>('preview_clear_local_messages', { req }),
  clearLocalMessages: (req: {
    serverId?: string;
    appId?: string;
    startTs?: number;
    endTs?: number;
    onlyRead: boolean;
    skipStarred: boolean;
  }) => invoke<number>('clear_local_messages', { req }),
  clearServerMessages: (req: {
    serverId: string;
    appId?: string;
    startTs?: number;
    endTs?: number;
    username?: string;
    password: string;
    alsoClearLocal: boolean;
  }) => invoke<ClearServerMessagesResult>('clear_server_messages', { req }),

  sendMessage: (req: {
    serverId: string;
    appId: string;
    title?: string;
    message: string;
    priority: number;
    useMarkdown: boolean;
    bigImageUrl?: string;
    clickUrl?: string;
  }) => invoke<MessageDto>('send_message', { req }),

  getUnreadCounts: () =>
    invoke<[number, [string, number][], [string, number][]]>('get_unread_counts'),
  getStorageStats: () => invoke<StorageStatsDto>('get_storage_stats'),
  getAppVersion: () => invoke<string>('get_app_version'),
  getStoragePathInfo: () => invoke<StoragePathInfoDto>('get_storage_path_info'),
  inspectStorageDir: (targetDir: string) =>
    invoke<StorageDirInspectDto>('inspect_storage_dir', { targetDir }),
  changeStorageDir: (req: { targetDir: string; mode: 'migrate' | 'use_existing' }) =>
    invoke<StoragePathInfoDto>('change_storage_dir', { req }),
  openStorageDir: () => invoke<void>('open_storage_dir'),
  getSettings: () => invoke<AppSettings>('get_settings'),
  saveSettings: (settings: AppSettings) => invoke<void>('save_settings', { settings }),

  openExternalUrl: (url: string) => openUrl(url),

  onMessage: (cb: (msg: MessageDto) => void): Promise<UnlistenFn> =>
    listen<MessageDto>('gotify://message', (e) => cb(e.payload)),
  onServerStatus: (cb: (ev: ServerStatusEvent) => void): Promise<UnlistenFn> =>
    listen<ServerStatusEvent>('gotify://server-status', (e) => cb(e.payload)),
  onSync: (cb: (serverId: string) => void): Promise<UnlistenFn> =>
    listen<string>('gotify://sync', (e) => cb(e.payload)),
  onToastQueue: (cb: (state: ToastQueueState) => void): Promise<UnlistenFn> =>
    listen<ToastQueueState>('gotify://toast-queue', (e) => cb(e.payload)),
  onSelectMessage: (cb: (messageId: number) => void): Promise<UnlistenFn> =>
    listen<number>('gotify://select-message', (e) => cb(e.payload)),
  onSettingsChanged: (cb: (settings: AppSettings) => void): Promise<UnlistenFn> =>
    listen<AppSettings>('gotify://settings-changed', (e) => cb(e.payload)),
  onMessageRead: (cb: (payload: [number, boolean]) => void): Promise<UnlistenFn> =>
    listen<[number, boolean]>('gotify://message-read', (e) => cb(e.payload)),
  onAppsUpdated: (cb: (serverId: string) => void): Promise<UnlistenFn> =>
    listen<string>('gotify://apps-updated', (e) => cb(e.payload))
};

export function renderMarkdownHtml(text: string): string {
  const parsed = marked.parse(text || '', { async: false, breaks: true }) as string;
  return DOMPurify.sanitize(parsed, { USE_PROFILES: { html: true } });
}

export function formatRelativeTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const now = new Date();
  const diffMs = now.getTime() - date.getTime();
  const diffMins = Math.floor(diffMs / 60000);
  if (diffMins < 1) return '刚刚';
  if (diffMins < 60) return `${diffMins}分钟前`;
  const isSameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  if (isSameDay) {
    return date.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' });
  }
  return date.toLocaleDateString('zh-CN', { month: '2-digit', day: '2-digit' });
}

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

export function formatMessageListDate(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const now = new Date();
  const mm = pad2(date.getMonth() + 1);
  const dd = pad2(date.getDate());
  const hh = pad2(date.getHours());
  const min = pad2(date.getMinutes());
  if (date.getFullYear() === now.getFullYear()) {
    return `${mm}-${dd} ${hh}:${min}`;
  }
  return `${date.getFullYear()}-${mm}-${dd} ${hh}:${min}`;
}

export function formatFullDateTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const yyyy = date.getFullYear();
  const mm = pad2(date.getMonth() + 1);
  const dd = pad2(date.getDate());
  const hh = pad2(date.getHours());
  const min = pad2(date.getMinutes());
  const ss = pad2(date.getSeconds());
  return `${yyyy}-${mm}-${dd} ${hh}:${min}:${ss}`;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function appColor(remoteId: number, name: string): string {
  const palette = ['#2563eb', '#dc2626', '#16a34a', '#d97706', '#7c3aed', '#0891b2', '#db2777'];
  let hash = remoteId;
  for (let i = 0; i < name.length; i++) hash += name.charCodeAt(i);
  return palette[Math.abs(hash) % palette.length];
}

export function customAppIconUrl(app?: ApplicationDto | null): string | null {
  const url = app?.imageUrl?.trim();
  if (!url || url.includes('static/defaultapp.png')) {
    return null;
  }
  return url;
}

export function highlightTextParts(
  text: string,
  query: string
): { text: string; hit: boolean }[] {
  const q = query.trim();
  if (!q || !text) return [{ text, hit: false }];
  const lower = text.toLowerCase();
  const needle = q.toLowerCase();
  const parts: { text: string; hit: boolean }[] = [];
  let pos = 0;
  while (pos < text.length) {
    const idx = lower.indexOf(needle, pos);
    if (idx === -1) {
      parts.push({ text: text.slice(pos), hit: false });
      break;
    }
    if (idx > pos) {
      parts.push({ text: text.slice(pos, idx), hit: false });
    }
    parts.push({ text: text.slice(idx, idx + q.length), hit: true });
    pos = idx + q.length;
  }
  return parts.length > 0 ? parts : [{ text, hit: false }];
}

export function parsePlainTextSegments(
  text: string
): { type: 'text' | 'url'; value: string }[] {
  if (!text) return [];
  const regex = /https?:\/\/[^\s<>"'`]+/g;
  const segments: { type: 'text' | 'url'; value: string }[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      segments.push({ type: 'text', value: text.slice(lastIndex, match.index) });
    }
    let url = match[0];
    let trailing = '';
    while (/[.,;:!?)]$/.test(url)) {
      if (url.endsWith(')') && (url.match(/\(/g)?.length ?? 0) >= (url.match(/\)/g)?.length ?? 0)) {
        break;
      }
      trailing = url.slice(-1) + trailing;
      url = url.slice(0, -1);
    }
    if (url) {
      segments.push({ type: 'url', value: url });
    }
    if (trailing) {
      segments.push({ type: 'text', value: trailing });
    }
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < text.length) {
    segments.push({ type: 'text', value: text.slice(lastIndex) });
  }
  return segments;
}
