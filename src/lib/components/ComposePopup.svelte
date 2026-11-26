<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../api';
  import type { ApplicationDto, MessageDto, ServerDto } from '../types';

  interface Props {
    open: boolean;
    servers: ServerDto[];
    apps: ApplicationDto[];
    defaultServerId: string;
    defaultAppId: string;
    onClose: () => void;
    onSent: (msg: MessageDto) => void;
    onNotify: (title: string, body: string, isError?: boolean) => void;
  }

  let { open, servers, apps, defaultServerId, defaultAppId, onClose, onSent, onNotify }: Props = $props();

  let dockMode = $state<'center' | 'corner'>('center');
  let minimized = $state(false);
  let serverId = $state('');
  let appId = $state('');
  let priority = $state(4);
  let title = $state('');
  let message = $state('');
  let useMarkdown = $state(true);
  let bigImageUrl = $state('');
  let clickUrl = $state('');
  let sending = $state(false);

  let wasOpen = false;

  $effect(() => {
    if (open && !wasOpen) {
      wasOpen = true;
      untrack(() => {
        minimized = false;
        const nextServerId =
          defaultServerId !== 'all' && servers.some((s) => s.id === defaultServerId)
            ? defaultServerId
            : servers[0]?.id ?? '';
        serverId = nextServerId;
        const nextApps = apps.filter((a) => a.serverId === nextServerId);
        appId =
          defaultAppId !== 'all' && nextApps.some((a) => a.id === defaultAppId)
            ? defaultAppId
            : nextApps[0]?.id ?? '';
      });
    } else if (!open) {
      wasOpen = false;
    }
  });

  let serverApps = $derived(apps.filter((a) => a.serverId === serverId));

  $effect(() => {
    const list = serverApps;
    const currentAppId = untrack(() => appId);
    if (!list.some((a) => a.id === currentAppId)) {
      appId = list[0]?.id ?? '';
    }
  });

  async function submitSend() {
    if (!serverId || !appId) {
      onNotify('无法发送', '请先在左侧添加服务器并选择发送应用', true);
      return;
    }
    if (!message.trim()) {
      onNotify('无法发送', '消息正文不能为空', true);
      return;
    }
    sending = true;
    try {
      const sent = await api.sendMessage({
        serverId,
        appId,
        title: title.trim() || undefined,
        message: message.trim(),
        priority: Number(priority),
        useMarkdown,
        bigImageUrl: bigImageUrl.trim() || undefined,
        clickUrl: clickUrl.trim() || undefined
      });
      title = '';
      message = '';
      bigImageUrl = '';
      clickUrl = '';
      onNotify('发送成功', '消息已推送至 Gotify 并保存至本地 SQLite');
      onSent(sent);
      onClose();
    } catch (err) {
      onNotify('发送失败', String(err), true);
    } finally {
      sending = false;
    }
  }

  function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    submitSend();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === 'Escape') {
      onClose();
    } else if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !sending) {
      e.preventDefault();
      submitSend();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  {#if dockMode === 'center'}
    <div
      role="presentation"
      onclick={onClose}
      class="fixed inset-0 bg-black/45 z-40 flex items-center justify-center p-4"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="发送消息"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => e.stopPropagation()}
        class="w-full max-w-2xl bg-[var(--card)] border border-[var(--border)] rounded-2xl shadow-2xl overflow-hidden flex flex-col"
      >
        <div class="px-5 py-3.5 bg-[var(--sidebar)] border-b border-[var(--border)] flex items-center justify-between">
          <span class="text-base font-semibold flex items-center gap-2">
            <span class="w-2.5 h-2.5 rounded-full bg-[var(--primary)]"></span>
            发送消息
          </span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              onclick={() => {
                dockMode = 'corner';
                minimized = false;
              }}
              class="px-2.5 py-1 rounded-lg bg-[var(--card)] border border-[var(--border)] hover:bg-[var(--accent)] text-sm text-[var(--muted)]"
            >
              停靠右下角
            </button>
            <button
              type="button"
              title="关闭 (Esc)"
              onclick={onClose}
              class="px-2.5 py-1 rounded-lg hover:bg-[var(--accent)] text-sm text-[var(--muted)]"
            >
              ✕
            </button>
          </div>
        </div>

        <form onsubmit={handleSubmit} class="p-5 space-y-4 text-sm">
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <label class="space-y-1.5">
              <span class="text-[var(--muted)] block">目标服务器</span>
              <select
                bind:value={serverId}
                class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
              >
                {#if servers.length === 0}
                  <option value="">请先添加服务器</option>
                {:else}
                  {#each servers as s}
                    <option value={s.id}>{s.name}</option>
                  {/each}
                {/if}
              </select>
            </label>
            <label class="space-y-1.5">
              <span class="text-[var(--muted)] block">发送应用</span>
              <select
                bind:value={appId}
                class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
              >
                {#if serverApps.length === 0}
                  <option value="">该服务器暂无应用</option>
                {:else}
                  {#each serverApps as a}
                    <option value={a.id}>{a.name}</option>
                  {/each}
                {/if}
              </select>
            </label>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-[var(--muted)]">消息优先级</span>
            <div class="flex items-center gap-1.5 flex-wrap">
              {#each [
                { label: '低 1', val: 1 },
                { label: '普通 4', val: 4 },
                { label: '高 7', val: 7 },
                { label: '紧急 10', val: 10 }
              ] as p}
                <button
                  type="button"
                  onclick={() => (priority = p.val)}
                  class={`px-2.5 py-1 rounded-lg border transition ${
                    priority === p.val
                      ? 'bg-[var(--primary)] text-[var(--primary-fg)] border-[var(--primary)] font-medium'
                      : 'bg-[var(--bg)] border-[var(--border)] hover:bg-[var(--accent)]'
                  }`}
                >
                  {p.label}
                </button>
              {/each}
              <input
                type="number"
                min="0"
                max="10"
                bind:value={priority}
                class="w-16 px-2 py-1 text-center rounded-lg bg-[var(--bg)] border border-[var(--border)]"
              />
            </div>
          </div>

          <input
            bind:value={title}
            type="text"
            placeholder="消息标题（选填）"
            class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)] text-[15px]"
          />

          <textarea
            bind:value={message}
            rows="6"
            required
            placeholder="输入消息正文（支持 Markdown，Ctrl+Enter 快速发送）..."
            class="w-full px-3 py-2.5 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)] resize-y text-[15px] leading-relaxed"
          ></textarea>

          <details class="bg-[var(--sidebar)] border border-[var(--border)] rounded-xl px-3 py-2">
            <summary class="cursor-pointer text-[var(--muted)] select-none">
              高级选项：图片 URL / 点击跳转链接 (Gotify extras)
            </summary>
            <div class="pt-2.5 space-y-2">
              <input
                bind:value={bigImageUrl}
                type="url"
                placeholder="图片直链 URL（作为 bigImageUrl 大图展示）"
                class="w-full px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
              />
              <input
                bind:value={clickUrl}
                type="url"
                placeholder="点击通知跳转 URL（如 https://example.com）"
                class="w-full px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
              />
              <p class="text-[var(--muted)]">
                提示：Gotify 官方接口仅支持外部图片 URL，不支持直接上传本地图片文件。
              </p>
            </div>
          </details>

          <div class="flex items-center justify-between pt-1">
            <label class="flex items-center gap-2 cursor-pointer select-none">
              <input type="checkbox" bind:checked={useMarkdown} class="accent-[var(--primary)] w-4 h-4" />
              <span>启用 Markdown 格式</span>
            </label>
            <div class="flex items-center gap-2">
              <button type="button" onclick={onClose} class="px-4 py-2 rounded-lg border border-[var(--border)] hover:bg-[var(--accent)]">
                取消
              </button>
              <button
                type="submit"
                disabled={sending || !appId}
                class="px-5 py-2 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium hover:opacity-90 disabled:opacity-60 transition"
              >
                {sending ? '发送中...' : '立即发送'}
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  {:else}
    <div class="fixed bottom-0 right-5 w-[480px] max-w-[calc(100vw-24px)] bg-[var(--card)] border border-[var(--border)] rounded-t-xl shadow-2xl z-30 flex flex-col overflow-hidden">
      <div
        role="button"
        tabindex="0"
        onclick={() => (minimized = !minimized)}
        onkeydown={(e) => e.key === 'Enter' && (minimized = !minimized)}
        class="px-4 py-2.5 bg-[var(--sidebar)] border-b border-[var(--border)] flex items-center justify-between cursor-pointer select-none"
      >
        <span class="text-sm font-semibold flex items-center gap-2">
          <span class="w-2 h-2 rounded-full bg-[var(--primary)]"></span>
          发送消息
        </span>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            onclick={(e) => {
              e.stopPropagation();
              dockMode = 'center';
              minimized = false;
            }}
            class="px-2 py-0.5 rounded hover:bg-[var(--accent)] text-sm text-[var(--muted)]"
          >
            居中窗口
          </button>
          <button
            type="button"
            onclick={(e) => {
              e.stopPropagation();
              minimized = !minimized;
            }}
            class="px-2 py-0.5 rounded hover:bg-[var(--accent)] text-sm text-[var(--muted)]"
          >
            {minimized ? '展开' : '收起'}
          </button>
          <button
            type="button"
            onclick={(e) => {
              e.stopPropagation();
              onClose();
            }}
            class="px-2 py-0.5 rounded hover:bg-[var(--accent)] text-sm text-[var(--muted)]"
          >
            ✕
          </button>
        </div>
      </div>

      {#if !minimized}
        <form onsubmit={handleSubmit} class="p-4 space-y-3 text-sm">
          <div class="grid grid-cols-2 gap-2.5">
            <label class="space-y-1">
              <span class="text-[var(--muted)] block">目标服务器</span>
              <select
                bind:value={serverId}
                class="w-full px-2.5 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none"
              >
                {#each servers as s}
                  <option value={s.id}>{s.name}</option>
                {/each}
              </select>
            </label>
            <label class="space-y-1">
              <span class="text-[var(--muted)] block">发送应用</span>
              <select
                bind:value={appId}
                class="w-full px-2.5 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none"
              >
                {#if serverApps.length === 0}
                  <option value="">该服务器暂无应用</option>
                {:else}
                  {#each serverApps as a}
                    <option value={a.id}>{a.name}</option>
                  {/each}
                {/if}
              </select>
            </label>
          </div>

          <div class="flex items-center justify-between gap-2">
            <span class="text-[var(--muted)]">优先级</span>
            <div class="flex items-center gap-1">
              {#each [1, 4, 7, 10] as p}
                <button
                  type="button"
                  onclick={() => (priority = p)}
                  class={`px-2 py-0.5 rounded border transition ${
                    priority === p
                      ? 'bg-[var(--primary)] text-[var(--primary-fg)] border-[var(--primary)]'
                      : 'border-[var(--border)] hover:bg-[var(--accent)]'
                  }`}
                >
                  {p}
                </button>
              {/each}
              <input
                type="number"
                min="0"
                max="10"
                bind:value={priority}
                class="w-14 px-1.5 py-0.5 text-center rounded bg-[var(--bg)] border border-[var(--border)]"
              />
            </div>
          </div>

          <input
            bind:value={title}
            type="text"
            placeholder="消息标题（选填）"
            class="w-full px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
          />

          <textarea
            bind:value={message}
            rows="5"
            required
            placeholder="输入消息正文（支持 Markdown，Ctrl+Enter 快速发送）..."
            class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)] resize-y"
          ></textarea>

          <div class="flex items-center justify-between pt-1">
            <label class="flex items-center gap-1.5 cursor-pointer select-none">
              <input type="checkbox" bind:checked={useMarkdown} class="accent-[var(--primary)]" />
              <span>启用 Markdown</span>
            </label>
            <button
              type="submit"
              disabled={sending || !appId}
              class="px-4 py-1.5 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium hover:opacity-90 disabled:opacity-60 transition"
            >
              {sending ? '发送中...' : '立即发送'}
            </button>
          </div>
        </form>
      {/if}
    </div>
  {/if}
{/if}
