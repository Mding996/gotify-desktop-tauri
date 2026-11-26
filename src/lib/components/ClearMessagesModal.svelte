<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../api';
  import type { ApplicationDto, ServerDto } from '../types';

  interface Props {
    open: boolean;
    initialTab?: 'local' | 'server';
    servers: ServerDto[];
    apps: ApplicationDto[];
    defaultServerId: string;
    defaultAppId: string;
    onClose: () => void;
    onCleared: () => Promise<void>;
    onNotify: (title: string, body: string, isError?: boolean) => void;
  }

  let {
    open,
    initialTab = 'local',
    servers,
    apps,
    defaultServerId,
    defaultAppId,
    onClose,
    onCleared,
    onNotify
  }: Props = $props();

  let activeTab = $state<'local' | 'server'>('local');
  let serverId = $state('all');
  let appId = $state('all');
  let rangePreset = $state<'all' | 'before7d' | 'before30d' | 'custom'>('all');
  let customStartDate = $state('');
  let customEndDate = $state('');
  let onlyRead = $state(false);
  let skipStarred = $state(true);

  // 服务端清理专用状态
  let serverUsername = $state('');
  let serverPassword = $state('');
  let alsoClearLocal = $state(false);

  let previewCount = $state<number | null>(null);
  let loadingPreview = $state(false);
  let clearing = $state(false);
  let errorMsg = $state('');

  let wasOpen = false;

  $effect(() => {
    if (open && !wasOpen) {
      wasOpen = true;
      untrack(() => {
        activeTab = initialTab;
        errorMsg = '';
        serverPassword = '';
        serverUsername = '';
        const nextServerId =
          initialTab === 'server'
            ? defaultServerId !== 'all' && servers.some((s) => s.id === defaultServerId)
              ? defaultServerId
              : servers[0]?.id ?? ''
            : defaultServerId === 'all' || servers.some((s) => s.id === defaultServerId)
              ? defaultServerId
              : 'all';
        serverId = nextServerId;
        appId =
          nextServerId &&
          nextServerId !== 'all' &&
          apps.some((a) => a.id === defaultAppId && a.serverId === nextServerId)
            ? defaultAppId
            : 'all';
      });
    } else if (!open) {
      wasOpen = false;
    }
  });

  function switchTab(next: 'local' | 'server') {
    activeTab = next;
    errorMsg = '';
    serverPassword = '';
    if (next === 'server' && (serverId === 'all' || !servers.some((s) => s.id === serverId))) {
      serverId = servers[0]?.id ?? '';
      appId = 'all';
    }
  }

  let selectedServer = $derived(servers.find((s) => s.id === serverId) ?? null);
  let serverApps = $derived(
    !serverId || serverId === 'all' ? [] : apps.filter((a) => a.serverId === serverId)
  );

  $effect(() => {
    const sid = serverId;
    const currentAppId = untrack(() => appId);
    if (!sid || sid === 'all') {
      if (currentAppId !== 'all') appId = 'all';
    } else if (currentAppId !== 'all' && !serverApps.some((a) => a.id === currentAppId)) {
      appId = 'all';
    }
  });

  function buildRange(): { startTs?: number; endTs?: number; invalid: boolean } {
    if (rangePreset === 'before7d') {
      return { endTs: Date.now() - 7 * 24 * 3600 * 1000, invalid: false };
    }
    if (rangePreset === 'before30d') {
      return { endTs: Date.now() - 30 * 24 * 3600 * 1000, invalid: false };
    }
    if (rangePreset === 'custom') {
      let startTs: number | undefined;
      let endTs: number | undefined;
      if (customStartDate) {
        const [y, m, d] = customStartDate.split('-').map(Number);
        startTs = new Date(y, m - 1, d, 0, 0, 0, 0).getTime();
      }
      if (customEndDate) {
        const [y, m, d] = customEndDate.split('-').map(Number);
        endTs = new Date(y, m - 1, d, 23, 59, 59, 999).getTime();
      }
      if (!startTs && !endTs) {
        return { invalid: true };
      }
      if (startTs && endTs && startTs > endTs) {
        return { startTs, endTs, invalid: true };
      }
      return { startTs, endTs, invalid: false };
    }
    return { invalid: false };
  }

  $effect(() => {
    if (!open || activeTab !== 'local') return;
    const _sid = serverId;
    const _aid = appId;
    const _preset = rangePreset;
    const _s = customStartDate;
    const _e = customEndDate;
    const _read = onlyRead;
    const _skipStar = skipStarred;
    const { startTs, endTs, invalid } = buildRange();
    if (invalid) {
      previewCount = null;
      return;
    }
    loadingPreview = true;
    api
      .previewClearLocalMessages({
        serverId: _sid,
        appId: _aid,
        startTs,
        endTs,
        onlyRead: _read,
        skipStarred: _skipStar
      })
      .then((count) => {
        previewCount = count;
      })
      .catch(() => {
        previewCount = null;
      })
      .finally(() => {
        loadingPreview = false;
      });
  });

  async function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = '';
    const { startTs, endTs, invalid } = buildRange();
    if (invalid) {
      errorMsg = '请检查自定义日期范围（需至少选择一个日期，且开始日期不能晚于结束日期）';
      return;
    }

    if (activeTab === 'local') {
      clearing = true;
      try {
        const removed = await api.clearLocalMessages({
          serverId,
          appId,
          startTs,
          endTs,
          onlyRead,
          skipStarred
        });
        await onCleared();
        onNotify('本地消息已清空', `共清理 ${removed} 条本地 SQLite 记录，服务端消息不受影响`);
        onClose();
      } catch (err) {
        errorMsg = String(err);
      } finally {
        clearing = false;
      }
      return;
    }

    if (!serverId || serverId === 'all') {
      errorMsg = '请选择要清空消息的目标服务器';
      return;
    }
    if (!serverPassword) {
      errorMsg = '请输入服务器密码进行校验';
      return;
    }

    clearing = true;
    try {
      const res = await api.clearServerMessages({
        serverId,
        appId,
        startTs,
        endTs,
        username: selectedServer?.username ? undefined : serverUsername.trim() || undefined,
        password: serverPassword,
        alsoClearLocal
      });
      serverPassword = '';
      await onCleared();
      const remoteSummary = res.bulkClearedAll
        ? '已清空所选范围内的全部服务器消息'
        : `已从服务器删除 ${res.deletedRemote ?? 0} 条消息`;
      const localSummary = alsoClearLocal ? `，同时清理本地 ${res.deletedLocal} 条` : '';
      onNotify('服务器消息清空完成', `${remoteSummary}${localSummary}`);
      onClose();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      clearing = false;
    }
  }

  function handleClose() {
    if (clearing) return;
    serverPassword = '';
    onClose();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (open && e.key === 'Escape' && !clearing) {
      handleClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <div
    role="presentation"
    onclick={handleClose}
    class="fixed inset-0 bg-black/45 z-50 flex items-center justify-center p-4"
  >
    <div
      role="dialog"
      aria-modal="true"
      aria-label="清空消息"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
      class="w-full max-w-lg bg-[var(--card)] border border-[var(--border)] rounded-2xl shadow-2xl overflow-hidden"
    >
      <div class="px-5 py-3.5 bg-[var(--sidebar)] border-b border-[var(--border)] flex items-center justify-between">
        <div class="flex items-center gap-2">
          <button
            type="button"
            disabled={clearing}
            onclick={() => switchTab('local')}
            class={`px-3 py-1.5 rounded-lg text-sm font-medium transition ${
              activeTab === 'local'
                ? 'bg-[var(--primary)] text-[var(--primary-fg)]'
                : 'bg-[var(--card)] border border-[var(--border)] text-[var(--muted)] hover:text-[var(--fg)]'
            }`}
          >
            清空本地消息
          </button>
          <button
            type="button"
            disabled={clearing}
            onclick={() => switchTab('server')}
            class={`px-3 py-1.5 rounded-lg text-sm font-medium transition ${
              activeTab === 'server'
                ? 'bg-[var(--error)] text-white'
                : 'bg-[var(--card)] border border-[var(--border)] text-[var(--muted)] hover:text-[var(--fg)]'
            }`}
          >
            清空服务器消息
          </button>
        </div>
        <button
          type="button"
          disabled={clearing}
          onclick={handleClose}
          class="text-sm text-[var(--muted)] hover:text-[var(--fg)] disabled:opacity-50"
        >
          关闭
        </button>
      </div>

      <form onsubmit={handleSubmit} class="p-5 space-y-4 text-sm">
        {#if activeTab === 'server'}
          <div class="p-3 rounded-xl bg-[var(--sidebar)] border border-[var(--error)] text-[var(--error)] text-sm">
            注意：此操作将永久删除 Gotify 服务器上的消息，执行前必须校验服务器密码！
          </div>
        {/if}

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
              onchange={() => {
                serverPassword = '';
                errorMsg = '';
              }}
              class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
            >
              {#if activeTab === 'local'}
                <option value="all">全部服务器</option>
              {:else if servers.length === 0}
                <option value="">请先添加服务器</option>
              {/if}
              {#each servers as s}
                <option value={s.id}>{s.name}</option>
              {/each}
            </select>
          </label>

          <label class="space-y-1.5">
            <span class="text-[var(--muted)] block">目标应用</span>
            <select
              bind:value={appId}
              disabled={!serverId || serverId === 'all'}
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
              { id: 'all', label: '全部时间' },
              { id: 'before7d', label: '7 天以前' },
              { id: 'before30d', label: '30 天以前' },
              { id: 'custom', label: '自定义日期' }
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

        {#if activeTab === 'local'}
          <div class="space-y-2">
            <label class="flex items-center gap-2 cursor-pointer select-none">
              <input type="checkbox" bind:checked={onlyRead} class="accent-[var(--primary)] w-4 h-4" />
              <span>仅清空已读消息（保留未读）</span>
            </label>
            <label class="flex items-center gap-2 cursor-pointer select-none">
              <input type="checkbox" bind:checked={skipStarred} class="accent-[var(--primary)] w-4 h-4" />
              <span>保留已标星消息（防止误删重要归档）</span>
            </label>
          </div>

          <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--border)] text-sm">
            {#if loadingPreview}
              <span class="text-[var(--muted)]">正在统计符合条件的本地消息...</span>
            {:else if previewCount === null}
              <span class="text-[var(--muted)]">请选择有效的日期范围以预览待清空数量</span>
            {:else}
              <span>
                预计清空本地 <strong>{previewCount}</strong> 条消息（仅删除本地 SQLite 记录，不影响 Gotify 服务端）
              </span>
            {/if}
          </div>
        {:else}
          <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--border)] space-y-2.5">
            <div class="text-sm font-medium">
              服务器密码校验
              {#if selectedServer?.username}
                <span class="text-xs text-[var(--muted)] font-normal">（验证账号：{selectedServer.username}）</span>
              {/if}
            </div>
            {#if !selectedServer?.username}
              <input
                bind:value={serverUsername}
                required
                placeholder="服务器登录用户名（如 admin）"
                class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
              />
            {/if}
            <input
              bind:value={serverPassword}
              type="password"
              required
              placeholder="输入该服务器登录密码以校验权限"
              class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--error)]"
            />
            <label class="flex items-center gap-2 cursor-pointer select-none pt-1">
              <input type="checkbox" bind:checked={alsoClearLocal} class="accent-[var(--error)] w-4 h-4" />
              <span>同时清空本地 SQLite 中对应范围的消息</span>
            </label>
          </div>
        {/if}

        <div class="flex justify-end gap-2 pt-2 border-t border-[var(--border)]">
          <button
            type="button"
            disabled={clearing}
            onclick={handleClose}
            class="px-4 py-2 rounded-lg border border-[var(--border)] hover:bg-[var(--accent)] disabled:opacity-50"
          >
            取消
          </button>
          {#if activeTab === 'local'}
            <button
              type="submit"
              disabled={clearing || previewCount === null || previewCount === 0}
              class="px-5 py-2 rounded-lg bg-[var(--error)] text-white font-medium hover:opacity-90 disabled:opacity-50"
            >
              {clearing ? '清空中...' : '确认清空本地消息'}
            </button>
          {:else}
            <button
              type="submit"
              disabled={clearing || !serverId || !serverPassword}
              class="px-5 py-2 rounded-lg bg-[var(--error)] text-white font-medium hover:opacity-90 disabled:opacity-50"
            >
              {clearing ? '校验并清空中...' : '校验密码并清空服务器消息'}
            </button>
          {/if}
        </div>
      </form>
    </div>
  </div>
{/if}
