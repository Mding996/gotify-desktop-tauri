<script lang="ts">
  import { save as openSaveDialog } from '@tauri-apps/plugin-dialog';
  import { api, formatBytes } from '../api';
  import type { AppSettings, StorageStatsDto } from '../types';
  import ConfirmModal from './ConfirmModal.svelte';
  import ToggleSwitch from './ToggleSwitch.svelte';

  interface Props {
    settings: AppSettings;
    stats: StorageStatsDto;
    onSettingsSaved: (next: AppSettings) => void;
    onCleaned: () => Promise<void>;
    onOpenClearModal: (tab: 'local' | 'server') => void;
    onNotify: (title: string, body: string, isError?: boolean) => void;
  }

  let { settings, stats, onSettingsSaved, onCleaned, onOpenClearModal, onNotify }: Props = $props();

  let draft = $state<AppSettings>({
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
  let keywordsText = $state('');
  let lastSettingsRef: AppSettings | null = null;
  let saving = $state(false);
  let exporting = $state(false);
  let cleanReadConfirmOpen = $state(false);
  let cleaningRead = $state(false);

  $effect(() => {
    const cur = settings;
    draft = { ...cur };
    if (cur !== lastSettingsRef) {
      lastSettingsRef = cur;
      keywordsText = (cur.muteKeywords ?? []).join('\n');
    }
  });

  async function saveKeywords() {
    draft.muteKeywords = keywordsText
      .split(/\r?\n|,|，/)
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    await save();
  }

  function priorityDescription(p: number): string {
    if (p === 0) return '所有级别均弹窗';
    if (p <= 3) return '低优先级及以上';
    if (p <= 6) return '普通重要及以上';
    if (p <= 8) return '仅重要告警';
    return '仅紧急最高优先级';
  }

  async function save() {
    saving = true;
    try {
      await api.saveSettings(draft);
      onSettingsSaved({ ...draft });
      onNotify('设置已保存', '所有配置已写入本地 SQLite 并立即生效');
    } catch (err) {
      onNotify('保存失败', String(err), true);
    } finally {
      saving = false;
    }
  }

  async function handleCleanRead() {
    cleaningRead = true;
    try {
      const removed = await api.cleanReadMessages();
      await onCleaned();
      onNotify('本地清理完成', `已从 SQLite 移除 ${removed} 条已读消息（已标星消息保留）`);
      cleanReadConfirmOpen = false;
    } catch (err) {
      onNotify('清理失败', String(err), true);
    } finally {
      cleaningRead = false;
    }
  }

  async function handleTestNotification() {
    try {
      await api.sendTestNotification();
    } catch (err) {
      onNotify('测试弹窗失败', String(err), true);
    }
  }

  async function handleExport(format: 'json' | 'csv') {
    const ext = format;
    const stamp = new Date().toISOString().slice(0, 10);
    const destPath = await openSaveDialog({
      title: `导出消息为 ${format.toUpperCase()}`,
      defaultPath: `gotify-messages-${stamp}.${ext}`,
      filters: [{ name: format.toUpperCase(), extensions: [ext] }]
    });
    if (!destPath) return;
    exporting = true;
    try {
      const count = await api.exportMessagesToFile({
        destPath,
        format,
        filter: 'all'
      });
      onNotify('导出成功', `已导出 ${count} 条归档消息到 ${destPath}`);
    } catch (err) {
      onNotify('导出失败', String(err), true);
    } finally {
      exporting = false;
    }
  }

  async function handleBackupDb() {
    const stamp = new Date().toISOString().slice(0, 10);
    const destPath = await openSaveDialog({
      title: '热备份本地 SQLite 数据库',
      defaultPath: `gotify-desktop-backup-${stamp}.db`,
      filters: [{ name: 'SQLite Database', extensions: ['db'] }]
    });
    if (!destPath) return;
    exporting = true;
    try {
      const bytes = await api.backupDatabaseToFile(destPath);
      onNotify('数据库备份完成', `已写入独立备份文件（${formatBytes(bytes)}）`);
    } catch (err) {
      onNotify('备份失败', String(err), true);
    } finally {
      exporting = false;
    }
  }
</script>

<div class="w-full max-w-4xl space-y-4 text-sm pb-6">
  <div class="flex items-center justify-between gap-3">
    <div>
      <h2 class="text-lg font-semibold">系统设置与本地 SQLite 存储</h2>
      <p class="text-xs text-[var(--muted)] mt-0.5">所有修改自动保存并立即生效</p>
    </div>
    {#if saving}
      <span class="text-xs px-2.5 py-1 rounded-full bg-[var(--accent)] text-[var(--primary)] font-medium">
        正在保存配置...
      </span>
    {/if}
  </div>

  <!-- 1. 通知控制 -->
  <div class="bg-[var(--card)] border border-[var(--border)] rounded-2xl p-5 space-y-4">
    <div class="flex items-center gap-2 font-semibold text-base">
      <svg class="w-4 h-4 text-[var(--primary)]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9" />
        <path d="M13.73 21a2 2 0 0 1-3.46 0" />
      </svg>
      <span>系统通知控制（支持按服务器 / 应用单独覆盖）</span>
    </div>

    <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--border)] space-y-2.5">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div class="font-medium">全局最低系统弹窗优先级</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">低于该优先级的消息仅静默存入 SQLite 并增加未读角标</div>
        </div>
        <span class="text-xs px-2.5 py-1 rounded-lg bg-[var(--card)] border border-[var(--border)] font-medium tabular-nums">
          ≥ 优先级 {draft.globalMinPriority} · {priorityDescription(draft.globalMinPriority)}
        </span>
      </div>
      <div class="space-y-1">
        <input
          type="range"
          min="0"
          max="10"
          bind:value={draft.globalMinPriority}
          onchange={save}
          class="w-full accent-[var(--primary)] cursor-pointer"
        />
        <div class="flex justify-between text-xs text-[var(--muted)] tabular-nums px-0.5">
          <span>0 全部弹窗</span>
          <span>4 普通</span>
          <span>7 高优</span>
          <span>10 仅紧急</span>
        </div>
      </div>
    </div>

    <div class="divide-y divide-[var(--border)]">
      <div class="py-3 flex items-center justify-between gap-4">
        <div>
          <div class="font-medium">短信验证码始终弹出托盘提醒</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">自动识别 OTP 验证码并附带「一键复制验证码」按钮</div>
        </div>
        <ToggleSwitch bind:checked={draft.alwaysPopupOtp} ariaLabel="短信验证码始终弹出托盘提醒" onchange={save} />
      </div>

      <div class="py-3 flex items-center justify-between gap-4">
        <div>
          <div class="font-medium">复制验证码后自动标为已读</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">在弹窗或消息列表中点击「复制验证码」后自动消除未读数</div>
        </div>
        <ToggleSwitch bind:checked={draft.autoMarkReadOnOtpCopy} ariaLabel="复制验证码后自动标为已读" onchange={save} />
      </div>

      <div class="py-3 flex items-center justify-between gap-4">
        <div>
          <div class="font-medium">弹窗提醒时播放提示音</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">触发系统弹窗时播放轻量双音提示（Web Audio 合成）</div>
        </div>
        <ToggleSwitch bind:checked={draft.notificationSound} ariaLabel="弹窗提醒时播放提示音" onchange={save} />
      </div>

      <div class="py-3 flex items-center justify-between gap-4">
        <div>
          <div class="font-medium">暂停全部系统弹窗通知</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">免打扰模式：后台仍持续接收消息并写入本地 SQLite</div>
        </div>
        <ToggleSwitch bind:checked={draft.notificationsPaused} ariaLabel="暂停全部系统弹窗通知" onchange={save} />
      </div>

      <div class="pt-3 flex flex-wrap items-center justify-between gap-3">
        <div>
          <div class="font-medium">桌面弹窗与提示音测试</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">发送一条包含模拟验证码的通知，预览右下角弹窗效果</div>
        </div>
        <button
          type="button"
          onclick={handleTestNotification}
          class="px-3.5 py-1.5 rounded-lg border border-[var(--border)] bg-[var(--sidebar)] hover:bg-[var(--hover)] transition font-medium"
        >
          发送测试弹窗
        </button>
      </div>
    </div>
  </div>

  <!-- 2. 免打扰时段与静默关键词规则 -->
  <div class="bg-[var(--card)] border border-[var(--border)] rounded-2xl p-5 space-y-4">
    <div class="flex items-center gap-2 font-semibold text-base">
      <svg class="w-4 h-4 text-[var(--primary)]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
      </svg>
      <span>免打扰时段与静默关键词规则</span>
    </div>

    <div class="divide-y divide-[var(--border)]">
      <div class="pb-3 space-y-3">
        <div class="flex items-center justify-between gap-4">
          <div>
            <div class="font-medium">启用定时免打扰时段</div>
            <div class="text-xs text-[var(--muted)] mt-0.5">指定时段内自动静音普通系统弹窗，消息仍会静默入库（支持跨午夜）</div>
          </div>
          <ToggleSwitch bind:checked={draft.dndEnabled} ariaLabel="启用定时免打扰时段" onchange={save} />
        </div>

        {#if draft.dndEnabled}
          <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--border)] flex flex-wrap items-center justify-between gap-4">
            <div class="flex items-center gap-2.5 text-xs">
              <span class="text-[var(--muted)]">免打扰时段：</span>
              <input
                type="time"
                bind:value={draft.dndStart}
                onchange={save}
                class="px-2.5 py-1 rounded-lg bg-[var(--card)] border border-[var(--border)] font-mono"
              />
              <span class="text-[var(--muted)]">至</span>
              <input
                type="time"
                bind:value={draft.dndEnd}
                onchange={save}
                class="px-2.5 py-1 rounded-lg bg-[var(--card)] border border-[var(--border)] font-mono"
              />
            </div>
            <div class="flex items-center gap-2.5">
              <span class="text-xs text-[var(--muted)]">免打扰期间验证码仍允许弹窗</span>
              <ToggleSwitch bind:checked={draft.dndAllowOtp} ariaLabel="免打扰期间验证码仍允许弹窗" onchange={save} />
            </div>
          </div>
        {/if}
      </div>

      <div class="pt-3 space-y-2.5">
        <div class="flex items-center justify-between gap-3">
          <div>
            <div class="font-medium">静默关键词过滤（不区分大小写）</div>
            <div class="text-xs text-[var(--muted)] mt-0.5">标题或正文命中任一关键词时永不弹窗（每行一个，如：退订、营销、广告）</div>
          </div>
          <button
            type="button"
            onclick={saveKeywords}
            class="px-3.5 py-1.5 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] text-xs font-medium hover:opacity-90 transition shrink-0"
          >
            保存关键词
          </button>
        </div>
        <textarea
          bind:value={keywordsText}
          rows="3"
          placeholder="每行一个关键词，例如：&#10;退订&#10;UNLIMITED DATA"
          class="w-full px-3 py-2 rounded-xl bg-[var(--bg)] border border-[var(--border)] text-xs font-mono leading-relaxed resize-y"
        ></textarea>
        <div class="flex items-center justify-between gap-4 pt-1">
          <div>
            <div class="font-medium">命中静默关键词时自动标为已读</div>
            <div class="text-xs text-[var(--muted)] mt-0.5">开启后广告/推广消息入库同时自动消除未读角标，避免污染未读统计</div>
          </div>
          <ToggleSwitch bind:checked={draft.muteKeywordsMarkRead} ariaLabel="命中静默关键词时自动标为已读" onchange={save} />
        </div>
      </div>
    </div>
  </div>

  <!-- 3. 外观与桌面行为 -->
  <div class="bg-[var(--card)] border border-[var(--border)] rounded-2xl p-5 space-y-3">
    <div class="flex items-center gap-2 font-semibold text-base">
      <svg class="w-4 h-4 text-[var(--primary)]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <rect x="2" y="3" width="20" height="14" rx="2" />
        <path d="M8 21h8M12 17v4" />
      </svg>
      <span>界面外观与 Windows 桌面优化</span>
    </div>

    <div class="divide-y divide-[var(--border)]">
      <div class="py-3 flex flex-wrap items-center justify-between gap-4">
        <div>
          <div class="font-medium">外观主题</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">支持跟随系统浅色/深色主题自动切换</div>
        </div>
        <div class="inline-flex rounded-lg border border-[var(--border)] bg-[var(--sidebar)] p-0.5">
          {#each [
            { id: 'system', label: '跟随系统' },
            { id: 'light', label: '浅色' },
            { id: 'dark', label: '深色' }
          ] as opt}
            <button
              type="button"
              onclick={() => {
                draft.theme = opt.id as AppSettings['theme'];
                save();
              }}
              class={`px-3 py-1 rounded-md text-xs font-medium transition ${
                draft.theme === opt.id
                  ? 'bg-[var(--primary)] text-[var(--primary-fg)] shadow-xs'
                  : 'text-[var(--muted)] hover:text-[var(--fg)]'
              }`}
            >
              {opt.label}
            </button>
          {/each}
        </div>
      </div>

      <div class="py-3 flex flex-wrap items-center justify-between gap-4">
        <div>
          <div class="font-medium">阅读字号大小</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">调整全局界面与消息正文的基准字体尺寸</div>
        </div>
        <div class="inline-flex rounded-lg border border-[var(--border)] bg-[var(--sidebar)] p-0.5">
          {#each [
            { id: 'compact', label: '紧凑 14px' },
            { id: 'normal', label: '标准 15px' },
            { id: 'comfortable', label: '舒适 16px' }
          ] as opt}
            <button
              type="button"
              onclick={() => {
                draft.fontSize = opt.id as AppSettings['fontSize'];
                save();
              }}
              class={`px-3 py-1 rounded-md text-xs font-medium transition ${
                draft.fontSize === opt.id
                  ? 'bg-[var(--primary)] text-[var(--primary-fg)] shadow-xs'
                  : 'text-[var(--muted)] hover:text-[var(--fg)]'
              }`}
            >
              {opt.label}
            </button>
          {/each}
        </div>
      </div>

      <div class="py-3 flex items-center justify-between gap-4">
        <div>
          <div class="font-medium">关闭主窗口时释放前端界面，仅保留托盘后台</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">销毁 WebView2 窗口使后台内存降至最低，点击托盘随时恢复</div>
        </div>
        <ToggleSwitch bind:checked={draft.closeToTray} ariaLabel="关闭主窗口时释放前端界面" onchange={save} />
      </div>

      <div class="py-3 flex items-center justify-between gap-4">
        <div>
          <div class="font-medium">开机自动启动</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">随系统登录自动启动 Gotify 后台连接</div>
        </div>
        <ToggleSwitch bind:checked={draft.autoStart} ariaLabel="开机自动启动" onchange={save} />
      </div>

      <div class="pt-3 flex items-center justify-between gap-4">
        <div>
          <div class="font-medium">开机启动后直接静默最小化到系统托盘（推荐）</div>
          <div class="text-xs text-[var(--muted)] mt-0.5">搭配开机自启，不弹出主窗口直接后台值守</div>
        </div>
        <ToggleSwitch bind:checked={draft.silentStart} ariaLabel="开机启动后直接静默最小化到系统托盘" onchange={save} />
      </div>
    </div>
  </div>

  <!-- 3. SQLite 本地归档存储 -->
  <div class="bg-[var(--card)] border border-[var(--border)] rounded-2xl p-5 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2 font-semibold text-base">
        <svg class="w-4 h-4 text-[var(--primary)]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <ellipse cx="12" cy="5" rx="9" ry="3" />
          <path d="M3 5v14c0 1.66 4.03 3 9 3s9-1.34 9-3V5" />
          <path d="M3 12c0 1.66 4.03 3 9 3s9-1.34 9-3" />
        </svg>
        <span>SQLite 本地归档存储</span>
      </div>
      <div class="text-xs px-2.5 py-1 rounded-lg bg-[var(--sidebar)] border border-[var(--border)] tabular-nums">
        共 <strong>{stats.totalMessages}</strong> 条归档 · 未读 <strong>{stats.unreadMessages}</strong> 条 · 占用 <strong>{formatBytes(stats.dbSizeBytes)}</strong>
      </div>
    </div>

    <!-- 导出与备份区 -->
    <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--border)] flex flex-wrap items-center justify-between gap-3">
      <div>
        <div class="font-medium">数据导出与备份</div>
        <div class="text-xs text-[var(--muted)] mt-0.5">支持导出完整 JSON / UTF-8 CSV（Excel 直接可读）或在线热备份 .db 文件</div>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          disabled={exporting}
          onclick={() => handleExport('json')}
          class="px-3 py-1.5 rounded-lg bg-[var(--card)] border border-[var(--border)] hover:bg-[var(--hover)] disabled:opacity-50 transition"
        >
          导出 JSON
        </button>
        <button
          type="button"
          disabled={exporting}
          onclick={() => handleExport('csv')}
          class="px-3 py-1.5 rounded-lg bg-[var(--card)] border border-[var(--border)] hover:bg-[var(--hover)] disabled:opacity-50 transition"
        >
          导出 CSV
        </button>
        <button
          type="button"
          disabled={exporting}
          onclick={handleBackupDb}
          class="px-3 py-1.5 rounded-lg bg-[var(--card)] border border-[var(--border)] hover:bg-[var(--hover)] disabled:opacity-50 transition"
        >
          备份数据库 (.db)
        </button>
      </div>
    </div>

    <!-- 归档清理区 -->
    <div class="p-3.5 rounded-xl border border-[var(--error)]/35 bg-[var(--error)]/5 flex flex-wrap items-center justify-between gap-3">
      <div>
        <div class="font-medium text-[var(--error)]">归档清理与服务端删除</div>
        <div class="text-xs text-[var(--muted)] mt-0.5">本地归档优先：清理本地记录不影响服务端；清空服务端需先校验密码</div>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          onclick={() => (cleanReadConfirmOpen = true)}
          class="px-3 py-1.5 rounded-lg bg-[var(--card)] border border-[var(--border)] hover:bg-[var(--hover)] transition"
        >
          清理所有已读归档
        </button>
        <button
          type="button"
          onclick={() => onOpenClearModal('local')}
          class="px-3 py-1.5 rounded-lg bg-[var(--card)] border border-[var(--error)] text-[var(--error)] hover:bg-[var(--error)] hover:text-white transition"
        >
          按条件清空本地消息
        </button>
        <button
          type="button"
          onclick={() => onOpenClearModal('server')}
          class="px-3 py-1.5 rounded-lg bg-[var(--error)] text-white hover:opacity-90 transition"
        >
          清空服务器消息
        </button>
      </div>
    </div>
  </div>

  <!-- 4. 快捷键速查与版本 -->
  <div class="bg-[var(--card)] border border-[var(--border)] rounded-2xl px-5 py-4 flex flex-wrap items-center justify-between gap-3 text-xs text-[var(--muted)]">
    <div class="flex flex-wrap items-center gap-3">
      <span class="font-medium text-[var(--fg)]">快捷键：</span>
      <span class="flex items-center gap-1">
        <kbd class="px-1.5 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--border)] text-[var(--fg)]">Ctrl+F</kbd>
        搜索归档
      </span>
      <span class="flex items-center gap-1">
        <kbd class="px-1.5 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--border)] text-[var(--fg)]">Ctrl+N</kbd>
        发送消息
      </span>
      <span class="flex items-center gap-1">
        <kbd class="px-1.5 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--border)] text-[var(--fg)]">↑ / ↓</kbd>
        切换消息
      </span>
      <span class="flex items-center gap-1">
        <kbd class="px-1.5 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--border)] text-[var(--fg)]">Esc</kbd>
        清空搜索 / 关闭弹窗
      </span>
    </div>
    <span class="font-mono">Gotify Desktop v0.1.0</span>
  </div>
</div>

<ConfirmModal
  open={cleanReadConfirmOpen}
  title="确认清理所有已读归档"
  message="确定要清理本地 SQLite 中全部已读消息归档吗？"
  detail="将永久删除所有服务器下的已读消息记录（未读消息和已标星消息会保留）；不会影响 Gotify 服务端消息，重要历史建议先导出或备份。"
  confirmLabel="确认清理"
  tone="danger"
  busy={cleaningRead}
  onConfirm={handleCleanRead}
  onCancel={() => (cleanReadConfirmOpen = false)}
/>
