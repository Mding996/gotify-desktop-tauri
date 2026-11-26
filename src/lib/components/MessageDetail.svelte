<script lang="ts">
  import {
    api,
    appColor,
    customAppIconUrl,
    formatFullDateTime,
    parsePlainTextSegments,
    renderMarkdownHtml
  } from '../api';
  import { extractOtp } from '../otp';
  import type { ApplicationDto, MessageDto, ServerDto } from '../types';

  interface Props {
    message: MessageDto | null;
    servers: ServerDto[];
    apps: ApplicationDto[];
    onToggleRead: (msg: MessageDto) => void;
    onToggleStar: (msg: MessageDto) => void;
    onDeleted: (id: number) => void;
    onNotify: (title: string, body: string, isError?: boolean) => void;
  }

  let { message, servers, apps, onToggleRead, onToggleStar, onDeleted, onNotify }: Props = $props();

  let confirmOpen = $state(false);
  let alsoDeleteRemote = $state(false);
  let serverUsername = $state('');
  let serverPassword = $state('');
  let deleting = $state(false);
  let otpCopied = $state(false);

  $effect(() => {
    message?.id;
    confirmOpen = false;
    alsoDeleteRemote = false;
    serverUsername = '';
    serverPassword = '';
    otpCopied = false;
  });

  let server = $derived(servers.find((s) => s.id === message?.serverId));
  let app = $derived(
    apps.find(
      (a) => a.id === message?.appId || (a.serverId === message?.serverId && a.remoteId === message?.remoteAppId)
    )
  );
  let isMarkdown = $derived(
    message?.extras?.['client::display']?.contentType === 'text/markdown'
  );
  let bigImageUrl = $derived(
    message?.extras?.['client::notification']?.bigImageUrl as string | undefined
  );
  let clickUrl = $derived(
    message?.extras?.['client::notification']?.click?.url as string | undefined
  );
  let otpCode = $derived(
    message ? extractOtp(message.title, message.message) : null
  );

  async function copyContent() {
    if (!message) return;
    await api.copyToClipboard(message.message);
    onNotify('已复制', '消息正文已复制到剪贴板');
  }

  async function copyOtp() {
    if (!otpCode) return;
    await api.copyToClipboard(otpCode);
    otpCopied = true;
    onNotify('已复制验证码', `验证码 ${otpCode} 已复制到剪贴板`);
    setTimeout(() => {
      otpCopied = false;
    }, 2000);
  }

  async function confirmDelete() {
    if (!message) return;
    if (alsoDeleteRemote && !serverPassword) {
      onNotify('需要密码校验', '删除服务器消息必须先输入服务器密码', true);
      return;
    }
    deleting = true;
    try {
      await api.deleteMessage(
        message.id,
        alsoDeleteRemote,
        alsoDeleteRemote ? serverPassword : undefined,
        alsoDeleteRemote && !server?.username ? serverUsername.trim() : undefined
      );
      serverPassword = '';
      serverUsername = '';
      onNotify(
        '删除成功',
        alsoDeleteRemote ? '密码校验通过，已同时删除服务器与本地 SQLite 消息' : '已仅从本地 SQLite 删除'
      );
      onDeleted(message.id);
    } catch (err) {
      onNotify('删除失败', String(err), true);
    } finally {
      deleting = false;
    }
  }
</script>

{#if !message}
  <div class="h-full flex flex-col items-center justify-center text-center px-6 space-y-3">
    <div class="w-12 h-12 rounded-2xl bg-[var(--card)] border border-[var(--border)] flex items-center justify-center text-[var(--muted)]">
      <svg class="w-6 h-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6">
        <path d="M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6Z" />
        <path d="m4 7 8 6 8-6" />
      </svg>
    </div>
    <div class="space-y-1">
      <div class="text-sm font-medium text-[var(--fg)]">请在左侧选择一条消息查看详情</div>
      <div class="text-xs text-[var(--muted)]">
        支持 ↑ / ↓ 键快速切换 · 按 Ctrl+F 搜索归档 · 按 Ctrl+N 发送消息
      </div>
    </div>
  </div>
{:else}
  <div class="w-full space-y-4">
    <div class="bg-[var(--card)] border border-[var(--border)] rounded-2xl p-6 space-y-4">
      <div class="flex flex-wrap items-start justify-between gap-3 pb-4 border-b border-[var(--border)]">
        <div class="space-y-2 min-w-0">
          <div class="flex items-center gap-2 flex-wrap">
            <span class="text-sm px-2.5 py-0.5 rounded-md bg-[var(--sidebar)] border border-[var(--border)]">
              {server?.name ?? '未知服务器'}
            </span>
            <span class="text-sm px-2.5 py-0.5 rounded-md bg-[var(--sidebar)] border border-[var(--border)] flex items-center gap-1.5">
              {#if customAppIconUrl(app)}
                <img src={customAppIconUrl(app)!} alt={app?.name ?? ''} class="w-4 h-4 rounded object-cover" />
              {:else}
                <span
                  class="w-4 h-4 rounded text-white text-[11px] font-bold flex items-center justify-center"
                  style={`background:${appColor(message.remoteAppId, app?.name ?? 'app')}`}
                >
                  {(app?.name ?? String(message.remoteAppId)).slice(0, 1).toUpperCase()}
                </span>
              {/if}
              {app?.name ?? `App #${message.remoteAppId}`}
            </span>
            <span class="text-sm px-2.5 py-0.5 rounded-md bg-[var(--sidebar)] border border-[var(--border)] text-[var(--muted)]">
              优先级 {message.priority}
            </span>
            {#if message.direction === 'sent'}
              <span class="text-sm px-2 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--border)] text-[var(--muted)]">
                本地发送
              </span>
            {/if}
            <span class="text-sm text-[var(--muted)] tabular-nums">
              {formatFullDateTime(message.createdAt)} · 远程ID #{message.remoteMsgId}
            </span>
          </div>
          <h1 class="text-xl font-semibold break-words">{message.title || '(无标题)'}</h1>
        </div>

        <div class="flex items-center gap-2 shrink-0 flex-wrap">
          <button
            type="button"
            onclick={() => onToggleStar(message)}
            class={`text-sm px-3 py-1.5 rounded-lg border transition inline-flex items-center gap-1.5 ${
              message.isStarred
                ? 'bg-[var(--warning)]/15 border-[var(--warning)] text-[var(--warning)] font-medium'
                : 'bg-[var(--sidebar)] border-[var(--border)] hover:bg-[var(--hover)]'
            }`}
          >
            <span>{message.isStarred ? '★' : '☆'}</span>
            <span>{message.isStarred ? '已标星' : '标星'}</span>
          </button>
          <button
            type="button"
            onclick={copyContent}
            class="text-sm px-3 py-1.5 rounded-lg bg-[var(--sidebar)] border border-[var(--border)] hover:bg-[var(--hover)] transition inline-flex items-center gap-1.5"
          >
            <svg class="w-3.5 h-3.5 text-[var(--muted)]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <rect x="9" y="9" width="13" height="13" rx="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
            <span>复制正文</span>
          </button>
          <button
            type="button"
            onclick={() => onToggleRead(message)}
            class="text-sm px-3 py-1.5 rounded-lg bg-[var(--sidebar)] border border-[var(--border)] hover:bg-[var(--hover)] transition inline-flex items-center gap-1.5"
          >
            <svg class="w-3.5 h-3.5 text-[var(--muted)]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7Z" />
              <circle cx="12" cy="12" r="3" />
            </svg>
            <span>{message.isRead ? '标为未读' : '标为已读'}</span>
          </button>
          <button
            type="button"
            onclick={() => (confirmOpen = !confirmOpen)}
            class="text-sm px-3 py-1.5 rounded-lg border border-[var(--error)] text-[var(--error)] hover:bg-[var(--error)] hover:text-white transition inline-flex items-center gap-1.5"
          >
            <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6" />
            </svg>
            <span>删除</span>
          </button>
        </div>
      </div>

      {#if otpCode}
        <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--primary)]/40 flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3">
            <span class="text-sm text-[var(--muted)]">识别到验证码</span>
            <span class="text-xl font-mono font-bold tracking-[0.14em] select-all">{otpCode}</span>
          </div>
          <button
            type="button"
            onclick={copyOtp}
            class="px-3.5 py-1.5 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] text-sm font-medium hover:opacity-90 transition inline-flex items-center gap-1.5 shadow-sm"
          >
            <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <rect x="9" y="9" width="13" height="13" rx="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
            <span>{otpCopied ? '✓ 已复制验证码' : '一键复制验证码'}</span>
          </button>
        </div>
      {/if}

      {#if confirmOpen}
        <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--error)] space-y-3 text-sm">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <label class="flex items-center gap-2 cursor-pointer">
              <input type="checkbox" bind:checked={alsoDeleteRemote} class="accent-[var(--error)] w-4 h-4" />
              <span>同时从 Gotify 服务端删除（默认仅删除本地 SQLite 归档）</span>
            </label>
            <div class="flex items-center gap-2">
              <button
                type="button"
                onclick={() => {
                  confirmOpen = false;
                  serverPassword = '';
                }}
                class="px-3 py-1 rounded border border-[var(--border)]"
              >
                取消
              </button>
              <button
                type="button"
                disabled={deleting || (alsoDeleteRemote && !serverPassword)}
                onclick={confirmDelete}
                class="px-3.5 py-1 rounded bg-[var(--error)] text-white font-medium disabled:opacity-50"
              >
                {deleting ? '删除中...' : alsoDeleteRemote ? '校验密码并删除' : '确认删除'}
              </button>
            </div>
          </div>

          {#if alsoDeleteRemote}
            <div class="pt-2 border-t border-[var(--border)] space-y-2">
              <div class="text-xs text-[var(--muted)]">
                删除服务器消息需校验服务器密码{server?.username ? `（验证账号：${server.username}）` : ''}
              </div>
              <div class="flex flex-wrap gap-2">
                {#if !server?.username}
                  <input
                    bind:value={serverUsername}
                    placeholder="服务器用户名（如 admin）"
                    class="flex-1 min-w-[140px] px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
                  />
                {/if}
                <input
                  bind:value={serverPassword}
                  type="password"
                  placeholder="输入服务器密码以确认删除"
                  class="flex-1 min-w-[200px] px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--error)]"
                />
              </div>
            </div>
          {/if}
        </div>
      {/if}

      <div class="md-body text-[1rem] leading-[1.75] break-words">
        {#if isMarkdown}
          {@html renderMarkdownHtml(message.message)}
        {:else}
          <p class="whitespace-pre-wrap">
            {#each parsePlainTextSegments(message.message) as seg}
              {#if seg.type === 'url'}
                <button
                  type="button"
                  onclick={() => api.openExternalUrl(seg.value)}
                  class="text-[var(--link)] underline underline-offset-2 hover:opacity-80 break-all text-left inline"
                >
                  {seg.value}
                </button>
              {:else}
                {seg.value}
              {/if}
            {/each}
          </p>
        {/if}
      </div>

      {#if bigImageUrl}
        <div class="pt-2">
          <img src={bigImageUrl} alt="通知大图" class="rounded-xl border border-[var(--border)] max-w-full" />
        </div>
      {/if}

      {#if clickUrl}
        <div class="pt-2">
          <button
            type="button"
            onclick={() => api.openExternalUrl(clickUrl)}
            class="inline-flex items-center gap-1.5 text-sm px-3.5 py-2 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium hover:opacity-90"
          >
            打开关联链接 ({clickUrl})
          </button>
        </div>
      {/if}
    </div>

    <details class="bg-[var(--card)] border border-[var(--border)] rounded-xl p-3.5 text-sm">
      <summary class="cursor-pointer text-[var(--muted)] select-none">查看原始 Extras / 本地存储元数据</summary>
      <pre class="mt-2.5 p-3 rounded-lg bg-[var(--sidebar)] overflow-x-auto font-mono text-xs">{JSON.stringify(
        {
          localId: message.id,
          serverId: message.serverId,
          remoteMsgId: message.remoteMsgId,
          direction: message.direction,
          createdAt: message.createdAt,
          extras: message.extras
        },
        null,
        2
      )}</pre>
    </details>
  </div>
{/if}
