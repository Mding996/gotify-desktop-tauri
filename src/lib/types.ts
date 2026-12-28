export interface ServerDto {
  id: string;
  name: string;
  url: string;
  authMode: 'password' | 'token';
  username: string | null;
  status: 'online' | 'connecting' | 'reconnecting' | 'error' | 'disabled';
  lastError: string | null;
  minPriority: number | null;
  enabled: boolean;
  allowInsecureTls: boolean;
  lastSyncedRemoteId: number;
  createdAt: string;
}

export interface ApplicationDto {
  id: string;
  serverId: string;
  remoteId: number;
  name: string;
  description: string;
  imageUrl: string | null;
  localIconPath: string | null;
  hasAppToken: boolean;
  appTokenPreview: string | null;
  minPriority: number | null;
  defaultPriority: number;
  internal: boolean;
  lastUsed: string | null;
}

export interface ClientDto {
  id: number;
  name: string;
  tokenPreview: string;
}

export interface MessageDto {
  id: number;
  serverId: string;
  appId: string | null;
  remoteAppId: number;
  remoteMsgId: number;
  title: string;
  message: string;
  priority: number;
  extras: Record<string, any> | null;
  direction: 'received' | 'sent';
  isRead: boolean;
  isStarred: boolean;
  createdAt: string;
}

export interface AppSettings {
  globalMinPriority: number;
  closeToTray: boolean;
  autoStart: boolean;
  silentStart: boolean;
  theme: 'system' | 'light' | 'dark';
  notificationsPaused: boolean;
  alwaysPopupOtp: boolean;
  notificationSound: boolean;
  fontSize: 'compact' | 'normal' | 'comfortable';
  autoMarkReadOnOtpCopy: boolean;
  muteKeywords: string[];
  muteKeywordsMarkRead: boolean;
  dndEnabled: boolean;
  dndStart: string;
  dndEnd: string;
  dndAllowOtp: boolean;
}

export interface ToastNotificationPayload {
  messageId: number;
  serverName: string;
  appName: string;
  title: string;
  message: string;
  priority: number;
  otpCode: string | null;
  createdAt: string;
}

export interface ToastQueueState {
  items: ToastNotificationPayload[];
  soundEnabled: boolean;
  autoMarkReadOnOtpCopy: boolean;
}

export interface CreateAppResult {
  app: ApplicationDto;
  token: string | null;
}

export interface StorageStatsDto {
  totalMessages: number;
  unreadMessages: number;
  dbSizeBytes: number;
}

export interface StoragePathInfoDto {
  dbPath: string;
  dbDir: string;
  defaultDbDir: string;
  isCustom: boolean;
}

export interface StorageDirInspectDto {
  targetDir: string;
  targetDbPath: string;
  isSameDir: boolean;
  hasExistingDb: boolean;
  existingDbSizeBytes: number;
}

export interface SyncHistoryResult {
  fetched: number;
  inserted: number;
  reachedEnd: boolean;
}

export interface ClearServerMessagesResult {
  deletedRemote: number | null;
  deletedLocal: number;
  bulkClearedAll: boolean;
}

export interface ServerStatusEvent {
  serverId: string;
  status: string;
  lastError: string | null;
}
