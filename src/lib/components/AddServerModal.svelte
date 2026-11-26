<script lang="ts">
  import { api } from '../api';
  import type { ServerDto } from '../types';

  interface Props {
    open: boolean;
    onClose: () => void;
    onCreated: (server: ServerDto) => void;
    onNotify: (title: string, body: string, isError?: boolean) => void;
  }

  let { open, onClose, onCreated, onNotify }: Props = $props();

  let name = $state('');
  let url = $state('');
  let authMode = $state<'password' | 'token'>('password');
  let username = $state('');
  let password = $state('');
  let clientToken = $state('');
  let allowInsecureTls = $state(false);
  let submitting = $state(false);
  let errorMsg = $state('');

  async function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = '';
    submitting = true;
    try {
      const server = await api.addServer({
        name: name.trim() || url.trim(),
        url: url.trim(),
        authMode,
        username: authMode === 'password' ? username.trim() : undefined,
        password: authMode === 'password' ? password : undefined,
        clientToken: authMode === 'token' ? clientToken.trim() : undefined,
        allowInsecureTls
      });
      name = '';
      url = '';
      username = '';
      password = '';
      clientToken = '';
      allowInsecureTls = false;
      onNotify('服务器已添加', `${server.name} 已接入并同步应用`);
      onCreated(server);
      onClose();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      submitting = false;
    }
  }
</script>

{#if open}
  <div class="fixed inset-0 bg-black/50 z-50 flex items-center justify-center p-4">
    <div class="w-full max-w-md bg-[var(--card)] border border-[var(--border)] rounded-2xl shadow-xl overflow-hidden">
      <div class="px-5 py-3.5 border-b border-[var(--border)] flex items-center justify-between">
        <h3 class="text-base font-semibold">添加 Gotify 服务器</h3>
        <button type="button" onclick={onClose} class="text-sm text-[var(--muted)] hover:text-[var(--fg)]">关闭</button>
      </div>

      <form onsubmit={handleSubmit} class="p-5 space-y-3.5 text-sm">
        {#if errorMsg}
          <div class="p-3 rounded-lg border border-[var(--error)] text-[var(--error)] bg-[var(--sidebar)]">
            {errorMsg}
          </div>
        {/if}

        <label class="block space-y-1.5">
          <span class="text-[var(--muted)]">服务器备注名称</span>
          <input
            bind:value={name}
            required
            placeholder="例如：HomeLab NAS"
            class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
          />
        </label>

        <label class="block space-y-1.5">
          <span class="text-[var(--muted)]">服务器地址</span>
          <input
            bind:value={url}
            required
            placeholder="https://push.example.com"
            class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
          />
        </label>

        <div class="space-y-1.5">
          <span class="text-[var(--muted)] block">认证方式</span>
          <div class="grid grid-cols-2 gap-2">
            <button
              type="button"
              onclick={() => (authMode = 'password')}
              class={`py-2 rounded-lg border font-medium transition ${
                authMode === 'password'
                  ? 'bg-[var(--primary)] text-[var(--primary-fg)] border-[var(--primary)]'
                  : 'border-[var(--border)] hover:bg-[var(--accent)]'
              }`}
            >
              账号密码（推荐）
            </button>
            <button
              type="button"
              onclick={() => (authMode = 'token')}
              class={`py-2 rounded-lg border font-medium transition ${
                authMode === 'token'
                  ? 'bg-[var(--primary)] text-[var(--primary-fg)] border-[var(--primary)]'
                  : 'border-[var(--border)] hover:bg-[var(--accent)]'
              }`}
            >
              仅 Token 模式
            </button>
          </div>
        </div>

        {#if authMode === 'password'}
          <div class="space-y-2.5">
            <input
              bind:value={username}
              required
              placeholder="用户名"
              class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
            />
            <input
              bind:value={password}
              type="password"
              required
              placeholder="密码（加密存入系统凭据库）"
              class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
            />
            <p class="text-[var(--muted)]">登录后将自动注册本机 Client Token 并同步所有应用。</p>
          </div>
        {:else}
          <div class="space-y-2.5">
            <input
              bind:value={clientToken}
              required
              placeholder="Client Token（用于接收消息）"
              class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
            />
            <p class="text-[var(--muted)]">受限模式仅收消息；在 Gotify v3 或填入 App Token 后也可发送消息。</p>
          </div>
        {/if}

        <label class="flex items-center gap-2 cursor-pointer pt-1">
          <input type="checkbox" bind:checked={allowInsecureTls} class="accent-[var(--primary)] w-4 h-4" />
          <span class="text-[var(--muted)]">允许自签名 HTTPS 证书（仅内网自建服务使用）</span>
        </label>

        <div class="flex justify-end gap-2 pt-2">
          <button type="button" onclick={onClose} class="px-3.5 py-2 rounded-lg border border-[var(--border)]">取消</button>
          <button
            type="submit"
            disabled={submitting}
            class="px-4 py-2 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium disabled:opacity-60"
          >
            {submitting ? '连接中...' : '连接并保存'}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}
