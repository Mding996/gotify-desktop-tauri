<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../api';
  import type { ApplicationDto, ServerDto, SyncHistoryResult } from '../types';

  interface Props {
    open: boolean;
    servers: ServerDto[];
    apps: ApplicationDto[];
    defaultServerId: string;
    defaultAppId: string;
    onClose: () => void;
    onSynced: (res: SyncHistoryResult, targetServerId: string, targetAppId: string) => Promise<void>;
    onNotify: (title: string, body: string, isError?: boolean) => void;
  }

  let { open, servers, apps, defaultServerId, defaultAppId, onClose, onSynced, onNotify }: Props = $props();

  let serverId = $state('all');
  let appId = $state('all');
  let rangePreset = $state<'7d' | '30d' | '90d' | 'custom' | 'all'>('7d');
  let customStartDate = $state('');
  let customEndDate = $state('');
  let maxMessages = $state(1000);
  let syncing = $state(false);
  let errorMsg = $state('');

  let wasOpen = false;

  $effect(() => {
    if (open && !wasOpen) {
      wasOpen = true;
      untrack(() => {
        errorMsg = '';
        const nextServerId =
          defaultServerId === 'all' || servers.some((s) => s.id === defaultServerId)
            ? defaultServerId
            : 'all';
        serverId = nextServerId;
        appId =
          nextServerId !== 'all' &&
          apps.some((a) => a.id === defaultAppId && a.serverId === nextServerId)
            ? defaultAppId
            : 'all';
      });
    } else if (!open) {
      wasOpen = false;
    }
  });

  let serverApps = $derived(
    serverId === 'all' ? [] : apps.filter((a) => a.serverId === serverId)
  );

  $effect(() => {
    const sid = serverId;
    const currentAppId = untrack(() => appId);
    if (sid === 'all') {
      if (currentAppId !== 'all') appId = 'all';
    } else if (currentAppId !== 'all' && !serverApps.some((a) => a.id === currentAppId)) {
      appId = 'all';
    }
  });

  function buildRange(): { startTs?: number; endTs?: number } {
    if (rangePreset === '7d') {
      return { startTs: Date.now() - 7 * 24 * 3600 * 1000 };
    }
    if (rangePreset === '30d') {
      return { startTs: Date.now() - 30 * 24 * 3600 * 1000 };
    }
    if (rangePreset === '90d') {
      return { startTs: Date.now() - 90 * 24 * 3600 * 1000 };
    }
    if (rangePreset === 'custom') {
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

  async function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = '';
    const { startTs, endTs } = buildRange();
    if (rangePreset === 'custom' && !startTs && !endTs) {
      errorMsg = '请至少选择一个开始或结束日期';
      return;
    }
    if (startTs && endTs && startTs > endTs) {
      errorMsg = '开始日期不能晚于结束日期';
      return;
    }
    syncing = true;
    try {
      const res = await api.syncHistoryMessages({
        serverId,
        appId,
        startTs,
        endTs,
        maxMessages
      });
      await onSynced(res, serverId, appId);
      onNotify(
        '历史消息拉取完成',
        `范围内匹配 ${res.fetched} 条，新增写入本地 ${res.inserted} 条${res.reachedEnd ? '' : '（已达单次拉取上限，可缩小时间范围或提高上限）'}`
      );
      onClose();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      syncing = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (open && e.key === 'Escape' && !syncing) {
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <div
    role="presentation"
    onclick={() => !syncing && onClose()}
    class="fixed inset-0 bg-black/45 z-50 flex items-center justify-center p-4"
  >
    <div
      role="dialog"
      aria-modal="true"
      aria-label="拉取历史消息"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
      class="w-full max-w-lg bg-[var(--card)] border border-[var(--border)] rounded-2xl shadow-2xl overflow-hidden"
    >
      <div class="px-5 py-3.5 bg-[var(--sidebar)] border-b border-[var(--border)] flex items-center justify-between">
        <h3 class="text-base font-semibold">拉取更早历史消息到本地</h3>
        <button
          type="button"
          disabled={syncing}
          onclick={onClose}
          class="text-sm text-[var(--muted)] hover:text-[var(--fg)] disabled:opacity-50"
        >
          关闭
        </button>
      </div>

      <form onsubmit={handleSubmit} class="p-5 space-y-4 text-sm">
        {#if errorMsg}
          <div class="p-3 rounded-lg border border-[var(--error)] text-[var(--error)] bg-[var(--sidebar)]">
            {errorMsg}
          </div>
        {/if}

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <label class="space-y-1.5">
            <span class="text-[var(--muted)] block">目标服务器</span>
            <select
              bind:value={serverId}
              class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
            >
              <option value="all">全部已启用服务器</option>
              {#each servers as s}
                <option value={s.id}>{s.name}</option>
              {/each}
            </select>
          </label>

          <label class="space-y-1.5">
            <span class="text-[var(--muted)] block">目标应用</span>
            <select
              bind:value={appId}
              disabled={serverId === 'all'}
              class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)] disabled:opacity-60"
            >
              <option value="all">全部应用</option>
              {#each serverApps as a}
                <option value={a.id}>{a.name}</option>
              {/each}
            </select>
          </label>
        </div>

        <div class="space-y-2">
          <span class="text-[var(--muted)] block">时间范围</span>
          <div class="flex flex-wrap gap-2">
            {#each [
              { id: '7d', label: '近 7 天' },
              { id: '30d', label: '近 30 天' },
              { id: '90d', label: '近 90 天' },
              { id: 'custom', label: '自定义日期' },
              { id: 'all', label: '全部历史' }
            ] as p}
              <button
                type="button"
                onclick={() => (rangePreset = p.id as typeof rangePreset)}
                class={`px-3 py-1.5 rounded-lg border transition ${
                  rangePreset === p.id
                    ? 'bg-[var(--primary)] text-[var(--primary-fg)] border-[var(--primary)] font-medium'
                    : 'bg-[var(--bg)] border-[var(--border)] hover:bg-[var(--accent)]'
                }`}
              >
                {p.label}
              </button>
            {/each}
          </div>

          {#if rangePreset === 'custom'}
            <div class="grid grid-cols-2 gap-3 pt-1">
              <label class="space-y-1">
                <span class="text-xs text-[var(--muted)] block">开始日期</span>
                <input
                  type="date"
                  bind:value={customStartDate}
                  class="w-full px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
                />
              </label>
              <label class="space-y-1">
                <span class="text-xs text-[var(--muted)] block">结束日期</span>
                <input
                  type="date"
                  bind:value={customEndDate}
                  class="w-full px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
                />
              </label>
            </div>
          {/if}
        </div>

        <div class="flex items-center justify-between gap-3">
          <span class="text-[var(--muted)]">单次最多拉取</span>
          <select
            bind:value={maxMessages}
            class="px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
          >
            <option value={500}>500 条</option>
            <option value={1000}>1000 条</option>
            <option value={2000}>2000 条</option>
          </select>
        </div>

        <p class="text-xs text-[var(--muted)] leading-relaxed">
          说明：新登录服务器时默认仅同步最近 100 条消息；通过此面板可按需补拉指定服务器、应用与时间段内的历史消息并写入本地 SQLite（已自动去重并标记为已读）。
        </p>

        <div class="flex justify-end gap-2 pt-2 border-t border-[var(--border)]">
          <button
            type="button"
            disabled={syncing}
            onclick={onClose}
            class="px-4 py-2 rounded-lg border border-[var(--border)] hover:bg-[var(--accent)] disabled:opacity-50"
          >
            取消
          </button>
          <button
            type="submit"
            disabled={syncing || servers.length === 0}
            class="px-5 py-2 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium hover:opacity-90 disabled:opacity-60"
          >
            {syncing ? '正在拉取...' : '开始拉取到本地'}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}
