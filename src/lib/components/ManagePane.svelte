<script lang="ts">
  import { untrack } from 'svelte';
  import { api, appColor, customAppIconUrl, formatRelativeTime } from '../api';
  import type { ApplicationDto, ClientDto, ServerDto } from '../types';
  import ConfirmModal from './ConfirmModal.svelte';
  import ToggleSwitch from './ToggleSwitch.svelte';

  interface Props {
    server: ServerDto | null;
    apps: ApplicationDto[];
    onRefresh: () => Promise<void>;
    onServerDeleted: (serverId: string) => Promise<void>;
    onOpenClearServer: (serverId: string) => void;
    onNotify: (title: string, body: string, isError?: boolean) => void;
  }

  let { server, apps, onRefresh, onServerDeleted, onOpenClearServer, onNotify }: Props = $props();

  let tab = $state<'apps' | 'clients' | 'server'>('apps');
  let clients = $state<ClientDto[]>([]);
  let loadingClients = $state(false);

  let newAppName = $state('');
  let newAppDesc = $state('');
  let creatingApp = $state(false);

  let manualTokenAppId = $state<string | null>(null);
  let manualTokenValue = $state('');

  // 编辑应用状态
  let editingAppId = $state<string | null>(null);
  let editName = $state('');
  let editDesc = $state('');
  let editDefaultPriority = $state(0);
  let savingEdit = $state(false);

  // 上传图标状态
  let uploadingAppId = $state<string | null>(null);
  let fileInputEl = $state<HTMLInputElement | null>(null);
  let pendingImageApp = $state<ApplicationDto | null>(null);

  // 重置 App Token 弹窗状态
  let resetTargetApp = $state<ApplicationDto | null>(null);
  let resetUsername = $state('');
  let resetPassword = $state('');
  let resettingToken = $state(false);
  let resetError = $state('');
  let regeneratedToken = $state<string | null>(null);
  let copiedNewToken = $state(false);

  // 新建应用后一次性 Token 展示弹窗
  let createdAppTokenModal = $state<{ name: string; token: string } | null>(null);
  let copiedCreatedToken = $state(false);

  // 危险操作统一二次确认弹窗状态
  type PendingConfirm =
    | { kind: 'deleteServer' }
    | { kind: 'deleteApp'; app: ApplicationDto }
    | { kind: 'deleteClient'; client: ClientDto }
    | { kind: 'deleteIcon'; app: ApplicationDto };
  let pendingConfirm = $state<PendingConfirm | null>(null);
  let confirmingAction = $state(false);

  let srvName = $state('');
  let srvUrl = $state('');
  let srvAllowInsecureTls = $state(false);
  let srvEnabled = $state(true);
  let srvMinPriority = $state<string>('inherit');
  let showCredUpdate = $state(false);
  let srvUpdateAuthMode = $state<'password' | 'token'>('password');
  let srvNewUsername = $state('');
  let srvNewPassword = $state('');
  let srvNewToken = $state('');
  let savingServer = $state(false);
  let reconnectingServer = $state(false);

  let lastFormServerId = '';
  let lastClientsServerId = '';

  $effect(() => {
    const srv = server;
    if (!srv) {
      lastFormServerId = '';
      lastClientsServerId = '';
      return;
    }
    if (srv.id !== lastFormServerId) {
      lastFormServerId = srv.id;
      untrack(() => {
        srvName = srv.name;
        srvUrl = srv.url;
        srvAllowInsecureTls = srv.allowInsecureTls;
        srvEnabled = srv.enabled;
        srvMinPriority = srv.minPriority === null ? 'inherit' : String(srv.minPriority);
        showCredUpdate = false;
        srvUpdateAuthMode = srv.authMode === 'token' ? 'token' : 'password';
        srvNewUsername = srv.username ?? '';
        srvNewPassword = '';
        srvNewToken = '';
      });
    }
    if (tab === 'clients' && srv.id !== lastClientsServerId) {
      lastClientsServerId = srv.id;
      loadClients();
    }
  });

  let serverApps = $derived(
    server ? apps.filter((a) => a.serverId === server.id) : []
  );

  async function loadClients() {
    if (!server) return;
    loadingClients = true;
    try {
      clients = await api.listClients(server.id);
    } catch (err) {
      onNotify('拉取客户端失败', String(err), true);
    } finally {
      loadingClients = false;
    }
  }

  async function handleSyncApps() {
    if (!server) return;
    try {
      await api.syncServerApps(server.id);
      await onRefresh();
      onNotify('同步完成', '已刷新该服务器下的应用列表');
    } catch (err) {
      onNotify('同步失败', String(err), true);
    }
  }

  async function handleCreateApp(e: SubmitEvent) {
    e.preventDefault();
    if (!server || !newAppName.trim()) return;
    creatingApp = true;
    try {
      const created = await api.createApplication({
        serverId: server.id,
        name: newAppName.trim(),
        description: newAppDesc.trim() || undefined
      });
      newAppName = '';
      newAppDesc = '';
      await onRefresh();
      if (created.token) {
        createdAppTokenModal = { name: created.app.name, token: created.token };
        copiedCreatedToken = false;
      } else {
        onNotify('应用已创建', `已创建应用「${created.app.name}」`);
      }
    } catch (err) {
      onNotify('创建应用失败', String(err), true);
    } finally {
      creatingApp = false;
    }
  }

  async function handleCopyCreatedToken() {
    if (!createdAppTokenModal) return;
    await api.copyToClipboard(createdAppTokenModal.token);
    copiedCreatedToken = true;
    onNotify('已复制 App Token', `已复制「${createdAppTokenModal.name}」的完整 Token`);
    setTimeout(() => {
      copiedCreatedToken = false;
    }, 2000);
  }

  function startEditApp(app: ApplicationDto) {
    if (editingAppId === app.id) {
      editingAppId = null;
      return;
    }
    editingAppId = app.id;
    editName = app.name;
    editDesc = app.description;
    editDefaultPriority = app.defaultPriority;
  }

  async function handleSaveEditApp(app: ApplicationDto) {
    if (!server || !editName.trim()) return;
    savingEdit = true;
    try {
      await api.updateApplication({
        serverId: server.id,
        appId: app.id,
        name: editName.trim(),
        description: editDesc.trim(),
        defaultPriority: Number(editDefaultPriority),
        minPriority: app.minPriority
      });
      editingAppId = null;
      await onRefresh();
      onNotify('应用已更新', `已保存「${editName.trim()}」的配置`);
    } catch (err) {
      onNotify('更新应用失败', String(err), true);
    } finally {
      savingEdit = false;
    }
  }

  function triggerIconUpload(app: ApplicationDto) {
    pendingImageApp = app;
    if (fileInputEl) {
      fileInputEl.value = '';
      fileInputEl.click();
    }
  }

  async function handleIconFileChange(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    const targetApp = pendingImageApp;
    if (!file || !server || !targetApp) return;

    if (file.size > 5 * 1024 * 1024) {
      onNotify('图片过大', '请选择小于 5 MB 的图片文件', true);
      return;
    }

    uploadingAppId = targetApp.id;
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result || ''));
        reader.onerror = () => reject(new Error('读取图片文件失败'));
        reader.readAsDataURL(file);
      });
      const base64 = dataUrl.includes(',') ? dataUrl.split(',')[1] : dataUrl;
      await api.uploadApplicationImage({
        serverId: server.id,
        appId: targetApp.id,
        fileName: file.name || 'icon.png',
        mimeType: file.type || 'image/png',
        dataBase64: base64
      });
      await onRefresh();
      onNotify('图标已更新', `已上传「${targetApp.name}」的自定义图标`);
    } catch (err) {
      onNotify('上传图标失败', String(err), true);
    } finally {
      uploadingAppId = null;
      pendingImageApp = null;
    }
  }

  async function handleDeleteIcon(app: ApplicationDto) {
    if (!server) return;
    uploadingAppId = app.id;
    try {
      await api.deleteApplicationImage(server.id, app.id);
      await onRefresh();
      onNotify('已恢复默认图标', `已清除「${app.name}」的自定义图标`);
    } catch (err) {
      onNotify('清除图标失败', String(err), true);
    } finally {
      uploadingAppId = null;
    }
  }

  function openResetTokenModal(app: ApplicationDto) {
    resetTargetApp = app;
    resetUsername = '';
    resetPassword = '';
    resetError = '';
    regeneratedToken = null;
    copiedNewToken = false;
  }

  function closeResetTokenModal() {
    if (resettingToken) return;
    resetTargetApp = null;
    resetPassword = '';
    resetError = '';
    regeneratedToken = null;
  }

  async function handleRegenerateToken(e: SubmitEvent) {
    e.preventDefault();
    if (!server || !resetTargetApp || !resetPassword) return;
    resettingToken = true;
    resetError = '';
    try {
      const token = await api.regenerateApplicationToken({
        serverId: server.id,
        appId: resetTargetApp.id,
        username: server.username ? undefined : resetUsername.trim() || undefined,
        password: resetPassword
      });
      resetPassword = '';
      regeneratedToken = token;
      await onRefresh();
      onNotify('App Token 已重置', `已为「${resetTargetApp.name}」生成新 Token 并同步到本机`);
    } catch (err) {
      resetError = String(err);
    } finally {
      resettingToken = false;
    }
  }

  async function handleCopyRegeneratedToken() {
    if (!regeneratedToken) return;
    await api.copyToClipboard(regeneratedToken);
    copiedNewToken = true;
    onNotify('已复制新 Token', '新 App Token 已复制到剪贴板');
    setTimeout(() => {
      copiedNewToken = false;
    }, 2000);
  }

  async function handleCopyToken(app: ApplicationDto) {
    if (!server) return;
    try {
      const token = await api.revealAppToken(server.id, app.id);
      await api.copyToClipboard(token);
      onNotify('已复制 App Token', `已复制「${app.name}」的完整 Token`);
    } catch (err) {
      onNotify('读取 Token 失败', String(err), true);
    }
  }

  async function handleSaveManualToken(app: ApplicationDto) {
    if (!server || !manualTokenValue.trim()) return;
    try {
      await api.setManualAppToken({
        serverId: server.id,
        appId: app.id,
        appToken: manualTokenValue.trim()
      });
      manualTokenAppId = null;
      manualTokenValue = '';
      await onRefresh();
      onNotify('已保存 App Token', `现在可以使用「${app.name}」发送消息`);
    } catch (err) {
      onNotify('保存失败', String(err), true);
    }
  }

  async function handleAppThreshold(app: ApplicationDto, val: string) {
    if (!server) return;
    try {
      await api.updateApplication({
        serverId: server.id,
        appId: app.id,
        name: app.name,
        description: app.description,
        defaultPriority: app.defaultPriority,
        minPriority: val === 'inherit' ? null : Number(val)
      });
      await onRefresh();
      onNotify('规则已保存', `应用「${app.name}」弹窗阈值已更新`);
    } catch (err) {
      onNotify('更新失败', String(err), true);
    }
  }

  async function handleDeleteApp(app: ApplicationDto) {
    if (!server) return;
    try {
      await api.deleteApplication(server.id, app.id);
      await onRefresh();
      onNotify('应用已删除', `已从服务端移除「${app.name}」`);
    } catch (err) {
      onNotify('删除应用失败', String(err), true);
    }
  }

  async function handleDeleteClient(clientId: number) {
    if (!server) return;
    try {
      await api.deleteClient(server.id, clientId);
      await loadClients();
      onNotify('客户端已移除', '服务端已吊销该 Client Token');
    } catch (err) {
      onNotify('删除客户端失败', String(err), true);
    }
  }

  async function handleReconnectServer() {
    if (!server) return;
    reconnectingServer = true;
    try {
      await api.reconnectServer(server.id);
      onNotify('已发起重连', `正在重新建立 ${server.name} 的 WebSocket 长连接`);
    } catch (err) {
      onNotify('重连失败', String(err), true);
    } finally {
      reconnectingServer = false;
    }
  }

  async function handleSaveServer(e: SubmitEvent) {
    e.preventDefault();
    if (!server) return;
    savingServer = true;
    try {
      await api.updateServer({
        id: server.id,
        name: srvName.trim() || server.name,
        enabled: srvEnabled,
        minPriority: srvMinPriority === 'inherit' ? null : Number(srvMinPriority),
        url: srvUrl.trim() || server.url,
        allowInsecureTls: srvAllowInsecureTls,
        authMode: showCredUpdate ? srvUpdateAuthMode : undefined,
        username: showCredUpdate && srvUpdateAuthMode === 'password' ? srvNewUsername.trim() || undefined : undefined,
        password: showCredUpdate && srvUpdateAuthMode === 'password' ? srvNewPassword || undefined : undefined,
        clientToken: showCredUpdate && srvUpdateAuthMode === 'token' ? srvNewToken.trim() || undefined : undefined
      });
      srvNewPassword = '';
      srvNewToken = '';
      showCredUpdate = false;
      await onRefresh();
      onNotify('服务器设置已保存', `${srvName.trim() || server.name} 配置已生效，本地归档已保留`);
    } catch (err) {
      onNotify('保存失败', String(err), true);
    } finally {
      savingServer = false;
    }
  }

  async function handleDeleteServer() {
    if (!server) return;
    try {
      await api.deleteServer(server.id);
      onNotify('已移除服务器', `${server.name} 及本地归档已移除`);
      await onServerDeleted(server.id);
    } catch (err) {
      onNotify('删除服务器失败', String(err), true);
    }
  }

  async function executePendingConfirm() {
    if (!pendingConfirm) return;
    const current = pendingConfirm;
    confirmingAction = true;
    try {
      if (current.kind === 'deleteServer') {
        await handleDeleteServer();
      } else if (current.kind === 'deleteApp') {
        await handleDeleteApp(current.app);
      } else if (current.kind === 'deleteClient') {
        await handleDeleteClient(current.client.id);
      } else if (current.kind === 'deleteIcon') {
        await handleDeleteIcon(current.app);
      }
      pendingConfirm = null;
    } finally {
      confirmingAction = false;
    }
  }

  let confirmDialogProps = $derived.by(() => {
    if (!pendingConfirm || !server) return null;
    if (pendingConfirm.kind === 'deleteServer') {
      return {
        title: '确认移除服务器',
        message: `确定要从本应用移除服务器「${server.name}」（${server.url}）吗？`,
        detail:
          '此操作会永久删除本机 SQLite 中该服务器的全部历史归档、应用记录和本地保存的登录凭据，且不可恢复；不会删除 Gotify 远端服务器上的数据。',
        confirmLabel: '确认移除',
        tone: 'danger' as const
      };
    }
    if (pendingConfirm.kind === 'deleteApp') {
      return {
        title: '确认删除远程应用',
        message: `确定要删除应用「${pendingConfirm.app.name}」（远程 ID #${pendingConfirm.app.remoteId}）吗？`,
        detail:
          '此操作将从 Gotify 服务端永久删除该应用，其 App Token 将立即失效，依赖该 Token 的外部推送脚本将无法继续发送消息。',
        confirmLabel: '确认删除',
        tone: 'danger' as const
      };
    }
    if (pendingConfirm.kind === 'deleteClient') {
      return {
        title: '确认吊销客户端',
        message: `确定要吊销客户端「${pendingConfirm.client.name}」（ID #${pendingConfirm.client.id}）吗？`,
        detail:
          '吊销后使用该 Client Token 的设备将立即断开连接且无法接收推送；若误删本机当前客户端，需要重新登录服务器。',
        confirmLabel: '确认吊销',
        tone: 'danger' as const
      };
    }
    return {
      title: '确认恢复默认图标',
      message: `确定要移除应用「${pendingConfirm.app.name}」的自定义图标并恢复默认图标吗？`,
      detail: '将同步删除 Gotify 服务端上保存的该应用图标图片（之后可随时重新上传）。',
      confirmLabel: '确认恢复',
      tone: 'warning' as const
    };
  });
</script>

<input
  bind:this={fileInputEl}
  type="file"
  accept="image/png,image/jpeg,image/gif,image/webp"
  onchange={handleIconFileChange}
  class="hidden"
/>

{#if !server}
  <div class="h-full flex items-center justify-center text-sm text-[var(--muted)]">
    请先在左栏添加或选择一个服务器
  </div>
{:else}
  <div class="w-full space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <div class="flex items-center gap-2.5 flex-wrap">
          <h2 class="text-lg font-semibold">{server.name} — 应用与客户端管理</h2>
          <button
            type="button"
            disabled={reconnectingServer || !server.enabled}
            onclick={handleReconnectServer}
            class="text-xs px-2.5 py-1 rounded-md bg-[var(--card)] border border-[var(--border)] hover:bg-[var(--accent)] disabled:opacity-50 transition"
          >
            {reconnectingServer ? '重连中...' : '立即重连'}
          </button>
        </div>
        <p class="text-sm text-[var(--muted)]">
          {server.url} · {server.authMode === 'password' ? '账号密码完全管理' : '仅 Token 受限模式'}
        </p>
      </div>
      <div class="flex items-center gap-2 text-sm">
        <button
          type="button"
          onclick={() => (tab = 'apps')}
          class={`px-3.5 py-1.5 rounded-lg ${
            tab === 'apps' ? 'bg-[var(--primary)] text-[var(--primary-fg)]' : 'bg-[var(--card)] border border-[var(--border)]'
          }`}
        >
          Applications ({serverApps.length})
        </button>
        <button
          type="button"
          onclick={() => {
            tab = 'clients';
            loadClients();
          }}
          class={`px-3.5 py-1.5 rounded-lg ${
            tab === 'clients' ? 'bg-[var(--primary)] text-[var(--primary-fg)]' : 'bg-[var(--card)] border border-[var(--border)]'
          }`}
        >
          Clients
        </button>
        <button
          type="button"
          onclick={() => (tab = 'server')}
          class={`px-3.5 py-1.5 rounded-lg ${
            tab === 'server' ? 'bg-[var(--primary)] text-[var(--primary-fg)]' : 'bg-[var(--card)] border border-[var(--border)]'
          }`}
        >
          服务器设置
        </button>
      </div>
    </div>

    {#if tab === 'apps'}
      <div class="flex items-center justify-between gap-2">
        <span class="text-sm text-[var(--muted)]">管理推送应用、自定义图标、App Token 与独立通知阈值</span>
        <button
          type="button"
          onclick={handleSyncApps}
          class="text-sm px-3 py-1.5 rounded-lg bg-[var(--card)] border border-[var(--border)] hover:bg-[var(--accent)]"
        >
          刷新同步应用
        </button>
      </div>

      {#if server.authMode === 'password'}
        <form
          onsubmit={handleCreateApp}
          class="bg-[var(--card)] border border-[var(--border)] rounded-xl p-4 flex flex-wrap gap-2.5 items-center text-sm"
        >
          <input
            bind:value={newAppName}
            required
            placeholder="新应用名称（如：NAS 备份）"
            class="flex-1 min-w-[160px] px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
          />
          <input
            bind:value={newAppDesc}
            placeholder="描述（选填）"
            class="flex-1 min-w-[160px] px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
          />
          <button
            type="submit"
            disabled={creatingApp}
            class="px-4 py-1.5 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium disabled:opacity-60"
          >
            {creatingApp ? '创建中...' : '+ 新建应用'}
          </button>
        </form>
      {:else}
        <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--border)] text-sm text-[var(--muted)]">
          当前服务器使用「仅 Token 模式」，无法远程新建或删除应用；但你可以编辑应用信息、更换图标或补填 App Token。
        </div>
      {/if}

      <div class="space-y-3">
        {#each serverApps as app}
          {@const iconUrl = customAppIconUrl(app)}
          <div class="bg-[var(--card)] border border-[var(--border)] rounded-xl p-4 space-y-3 text-sm">
            <div class="flex flex-wrap items-start justify-between gap-3">
              <div class="flex items-start gap-3 min-w-0">
                {#if iconUrl}
                  <img
                    src={iconUrl}
                    alt={app.name}
                    class="w-10 h-10 rounded-lg object-cover border border-[var(--border)] shrink-0"
                  />
                {:else}
                  <span
                    class="w-10 h-10 rounded-lg flex items-center justify-center text-white font-bold shrink-0"
                    style={`background:${appColor(app.remoteId, app.name)}`}
                  >
                    {app.name.slice(0, 1).toUpperCase()}
                  </span>
                {/if}
                <div class="min-w-0 space-y-1">
                  <div class="flex items-center gap-2 flex-wrap">
                    <span class="font-semibold text-[15px]">{app.name}</span>
                    {#if app.internal}
                      <span class="text-xs px-2 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--primary)]/40 text-[var(--primary)]">
                        内置应用
                      </span>
                    {/if}
                    <span class="text-xs px-2 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--border)] text-[var(--muted)]">
                      默认优先级 {app.defaultPriority}
                    </span>
                    <span class="text-xs text-[var(--muted)]">
                      最近活跃：{app.lastUsed ? formatRelativeTime(app.lastUsed) : '暂无推送记录'}
                    </span>
                  </div>
                  <div class="text-[var(--muted)] truncate">{app.description || '无描述'}</div>
                  <div class="flex items-center gap-2.5 flex-wrap pt-0.5 text-[13px]">
                    <span class="px-2.5 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--border)] text-[var(--fg)]">
                      App Token: {#if app.hasAppToken}<span class="font-mono">{app.appTokenPreview}</span>{:else}<span class="text-[var(--muted)]">未单独配置（Gotify v3 可直接发消息）</span>{/if}
                    </span>
                    {#if app.hasAppToken}
                      <button type="button" onclick={() => handleCopyToken(app)} class="text-[var(--link)] font-medium hover:underline">
                        复制 Token
                      </button>
                    {/if}
                    <button
                      type="button"
                      onclick={() => {
                        manualTokenAppId = manualTokenAppId === app.id ? null : app.id;
                        manualTokenValue = '';
                      }}
                      class="text-[var(--link)] font-medium hover:underline"
                    >
                      {app.hasAppToken ? '更新 Token' : '填入 Token'}
                    </button>
                    <button
                      type="button"
                      onclick={() => openResetTokenModal(app)}
                      class="text-[var(--link)] font-medium hover:underline"
                    >
                      重置 Token
                    </button>
                  </div>
                  <div class="flex items-center gap-3 pt-0.5 text-[13px]">
                    <button
                      type="button"
                      disabled={uploadingAppId === app.id}
                      onclick={() => triggerIconUpload(app)}
                      class="text-[var(--link)] font-medium hover:underline disabled:opacity-50"
                    >
                      {uploadingAppId === app.id ? '上传中...' : '更换图标'}
                    </button>
                    {#if iconUrl}
                      <button
                        type="button"
                        disabled={uploadingAppId === app.id}
                        onclick={() => (pendingConfirm = { kind: 'deleteIcon', app })}
                        class="text-[var(--muted)] font-medium hover:text-[var(--fg)] hover:underline disabled:opacity-50"
                      >
                        恢复默认图标
                      </button>
                    {/if}
                  </div>
                </div>
              </div>

              <div class="flex items-center gap-2 flex-wrap">
                <label class="flex items-center gap-1.5 text-[var(--muted)]">
                  弹窗阈值 ≥
                  <select
                    value={app.minPriority === null ? 'inherit' : String(app.minPriority)}
                    onchange={(e) => handleAppThreshold(app, (e.currentTarget as HTMLSelectElement).value)}
                    class="px-2 py-1 rounded bg-[var(--bg)] border border-[var(--border)]"
                  >
                    <option value="inherit">继承</option>
                    {#each [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as n}
                      <option value={String(n)}>优先级 {n}</option>
                    {/each}
                    <option value="99">静默</option>
                  </select>
                </label>
                <button
                  type="button"
                  onclick={() => startEditApp(app)}
                  class="px-2.5 py-1 rounded border border-[var(--border)] hover:bg-[var(--accent)] transition"
                >
                  {editingAppId === app.id ? '收起' : '编辑'}
                </button>
                {#if server.authMode === 'password' && !app.internal}
                  <button
                    type="button"
                    onclick={() => (pendingConfirm = { kind: 'deleteApp', app })}
                    class="px-2.5 py-1 rounded border border-[var(--error)] text-[var(--error)] hover:bg-[var(--error)] hover:text-white transition"
                  >
                    删除
                  </button>
                {/if}
              </div>
            </div>

            {#if editingAppId === app.id}
              <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--border)] space-y-2.5">
                <div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                  <label class="space-y-1">
                    <span class="text-xs text-[var(--muted)] block">应用名称</span>
                    <input
                      bind:value={editName}
                      required
                      class="w-full px-2.5 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
                    />
                  </label>
                  <label class="space-y-1">
                    <span class="text-xs text-[var(--muted)] block">应用描述</span>
                    <input
                      bind:value={editDesc}
                      placeholder="选填"
                      class="w-full px-2.5 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
                    />
                  </label>
                  <label class="space-y-1">
                    <span class="text-xs text-[var(--muted)] block">服务端默认优先级 (0-10)</span>
                    <input
                      type="number"
                      min="0"
                      max="10"
                      bind:value={editDefaultPriority}
                      class="w-full px-2.5 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
                    />
                  </label>
                </div>
                <div class="flex justify-end gap-2">
                  <button
                    type="button"
                    onclick={() => (editingAppId = null)}
                    class="px-3 py-1 rounded-lg border border-[var(--border)]"
                  >
                    取消
                  </button>
                  <button
                    type="button"
                    disabled={savingEdit || !editName.trim()}
                    onclick={() => handleSaveEditApp(app)}
                    class="px-3.5 py-1 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium disabled:opacity-60"
                  >
                    {savingEdit ? '保存中...' : '保存修改'}
                  </button>
                </div>
              </div>
            {/if}

            {#if manualTokenAppId === app.id}
              <div class="flex items-center gap-2 pt-1">
                <input
                  bind:value={manualTokenValue}
                  placeholder="粘贴该应用的 App Token"
                  class="flex-1 px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)] font-mono"
                />
                <button
                  type="button"
                  onclick={() => handleSaveManualToken(app)}
                  class="px-3.5 py-1.5 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium"
                >
                  保存
                </button>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {:else if tab === 'clients'}
      {#if loadingClients}
        <div class="p-6 text-center text-sm text-[var(--muted)]">正在加载客户端列表...</div>
      {:else}
        <div class="space-y-2.5">
          {#each clients as c}
            <div class="bg-[var(--card)] border border-[var(--border)] rounded-xl p-4 flex items-center justify-between text-sm">
              <div>
                <div class="font-semibold">{c.name}</div>
                <div class="text-[var(--muted)] font-mono text-xs mt-0.5">ID #{c.id} · Token: {c.tokenPreview}</div>
              </div>
              {#if server.authMode === 'password'}
                <button
                  type="button"
                  onclick={() => (pendingConfirm = { kind: 'deleteClient', client: c })}
                  class="px-3 py-1 rounded border border-[var(--error)] text-[var(--error)] hover:bg-[var(--error)] hover:text-white transition"
                >
                  吊销
                </button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    {:else}
      <form onsubmit={handleSaveServer} class="bg-[var(--card)] border border-[var(--border)] rounded-2xl p-5 space-y-3.5 text-sm">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <label class="block space-y-1.5">
            <span class="text-[var(--muted)]">服务器备注名称</span>
            <input bind:value={srvName} required class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)]" />
          </label>
          <label class="block space-y-1.5">
            <span class="text-[var(--muted)]">服务器地址 (URL)</span>
            <input bind:value={srvUrl} required class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] font-mono text-xs" />
          </label>
        </div>

        <div class="divide-y divide-[var(--border)]">
          <div class="py-3 flex items-center justify-between gap-4">
            <div>
              <div class="font-medium">允许自签名 / 不受信任的 HTTPS 证书</div>
              <div class="text-xs text-[var(--muted)] mt-0.5">仅内网自建 TLS 证书环境建议开启，同时作用于 REST 与 WebSocket</div>
            </div>
            <ToggleSwitch bind:checked={srvAllowInsecureTls} ariaLabel="允许自签名 HTTPS 证书" />
          </div>

          <div class="py-3 flex items-center justify-between gap-4">
            <div>
              <div class="font-medium">启用后台 WebSocket 接收</div>
              <div class="text-xs text-[var(--muted)] mt-0.5">关闭后将暂停该服务器的实时长连接接收，不影响已归档消息查看</div>
            </div>
            <ToggleSwitch bind:checked={srvEnabled} ariaLabel="启用后台 WebSocket 接收" />
          </div>

          <label class="pt-3 flex items-center justify-between gap-4">
            <div>
              <div class="font-medium">服务器级默认弹窗优先级阈值</div>
              <div class="text-xs text-[var(--muted)] mt-0.5">未单独设置阈值的应用将继承此规则</div>
            </div>
            <select bind:value={srvMinPriority} class="px-3 py-1.5 rounded-lg bg-[var(--bg)] border border-[var(--border)]">
              <option value="inherit">继承全局设置</option>
              {#each [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as n}
                <option value={String(n)}>≥ 优先级 {n}</option>
              {/each}
              <option value="99">全部静默</option>
            </select>
          </label>
        </div>

        <div class="p-3.5 rounded-xl bg-[var(--sidebar)] border border-[var(--border)] space-y-2.5">
          <div class="flex items-center justify-between gap-2">
            <span class="text-[var(--muted)]">在不删除本地 SQLite 归档的前提下更换登录凭据</span>
            <button
              type="button"
              onclick={() => (showCredUpdate = !showCredUpdate)}
              class="text-xs px-2.5 py-1 rounded-md border border-[var(--border)] bg-[var(--card)] hover:bg-[var(--accent)]"
            >
              {showCredUpdate ? '收起凭据修改' : '更新登录凭据'}
            </button>
          </div>
          {#if showCredUpdate}
            <div class="space-y-2.5 pt-2 border-t border-[var(--border)]">
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  onclick={() => (srvUpdateAuthMode = 'password')}
                  class={`text-xs px-3 py-1 rounded-md border ${
                    srvUpdateAuthMode === 'password'
                      ? 'bg-[var(--primary)] text-[var(--primary-fg)] border-[var(--primary)]'
                      : 'bg-[var(--bg)] border-[var(--border)]'
                  }`}
                >
                  使用用户名+密码更新
                </button>
                <button
                  type="button"
                  onclick={() => (srvUpdateAuthMode = 'token')}
                  class={`text-xs px-3 py-1 rounded-md border ${
                    srvUpdateAuthMode === 'token'
                      ? 'bg-[var(--primary)] text-[var(--primary-fg)] border-[var(--primary)]'
                      : 'bg-[var(--bg)] border-[var(--border)]'
                  }`}
                >
                  更新 Client Token
                </button>
              </div>
              {#if srvUpdateAuthMode === 'password'}
                <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                  <input
                    bind:value={srvNewUsername}
                    placeholder="用户名（如 admin）"
                    class="px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
                  />
                  <input
                    bind:value={srvNewPassword}
                    type="password"
                    placeholder="输入新密码（留空则保持不变）"
                    class="px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
                  />
                </div>
              {:else}
                <input
                  bind:value={srvNewToken}
                  placeholder="粘贴新的 Client Token（留空则保持不变）"
                  class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] font-mono text-xs"
                />
              {/if}
            </div>
          {/if}
        </div>

        {#if server.lastError}
          <div class="p-3 rounded-lg bg-[var(--sidebar)] border border-[var(--warning)] text-[var(--warning)]">
            最近状态信息：{server.lastError}
          </div>
        {/if}

        <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-[var(--border)]">
          <div class="flex items-center gap-2">
            <button
              type="button"
              onclick={() => onOpenClearServer(server.id)}
              class="px-3.5 py-1.5 rounded-lg border border-[var(--error)] text-[var(--error)] hover:bg-[var(--error)] hover:text-white transition"
            >
              清空该服务器消息
            </button>
            <button
              type="button"
              onclick={() => (pendingConfirm = { kind: 'deleteServer' })}
              class="px-3.5 py-1.5 rounded-lg border border-[var(--error)] text-[var(--error)] hover:bg-[var(--error)] hover:text-white transition"
            >
              移除此服务器及本地归档
            </button>
          </div>
          <button
            type="submit"
            disabled={savingServer}
            class="px-4 py-1.5 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium disabled:opacity-60"
          >
            {savingServer ? '校验并保存中...' : '保存服务器设置'}
          </button>
        </div>
      </form>
    {/if}
  </div>
{/if}

<!-- 重置 App Token 密码校验与结果弹窗 -->
{#if resetTargetApp && server}
  <div
    role="presentation"
    onclick={closeResetTokenModal}
    class="fixed inset-0 bg-black/45 z-50 flex items-center justify-center p-4"
  >
    <div
      role="dialog"
      aria-modal="true"
      aria-label="重置 App Token"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
      class="w-full max-w-md bg-[var(--card)] border border-[var(--border)] rounded-2xl shadow-2xl overflow-hidden"
    >
      <div class="px-5 py-3.5 bg-[var(--sidebar)] border-b border-[var(--border)] flex items-center justify-between">
        <h3 class="text-base font-semibold">重置 App Token — {resetTargetApp.name}</h3>
        <button
          type="button"
          disabled={resettingToken}
          onclick={closeResetTokenModal}
          class="text-sm text-[var(--muted)] hover:text-[var(--fg)]"
        >
          关闭
        </button>
      </div>

      {#if regeneratedToken}
        <div class="p-5 space-y-4 text-sm">
          <div class="p-3 rounded-xl bg-[var(--sidebar)] border border-[var(--success)] text-[var(--success)]">
            新 App Token 已生成并自动更新到本机凭据库，请立即复制保存（Gotify v3 仅展示这一次）。
          </div>
          <div class="p-3 rounded-xl bg-[var(--bg)] border border-[var(--border)] font-mono text-sm break-all select-all">
            {regeneratedToken}
          </div>
          <div class="flex justify-end gap-2">
            <button
              type="button"
              onclick={handleCopyRegeneratedToken}
              class="px-4 py-2 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium hover:opacity-90"
            >
              {copiedNewToken ? '✓ 已复制' : '一键复制新 Token'}
            </button>
            <button
              type="button"
              onclick={closeResetTokenModal}
              class="px-4 py-2 rounded-lg border border-[var(--border)] hover:bg-[var(--accent)]"
            >
              完成
            </button>
          </div>
        </div>
      {:else}
        <form onsubmit={handleRegenerateToken} class="p-5 space-y-4 text-sm">
          <div class="p-3 rounded-xl bg-[var(--sidebar)] border border-[var(--warning)] text-[var(--warning)]">
            重置后该应用原有的 App Token 将立即失效，外部转发脚本需同步更新。
          </div>

          {#if resetError}
            <div class="p-3 rounded-lg border border-[var(--error)] text-[var(--error)] bg-[var(--sidebar)]">
              {resetError}
            </div>
          {/if}

          <div class="space-y-2">
            <div class="text-[var(--muted)]">
              服务器密码校验{server.username ? `（验证账号：${server.username}）` : ''}
            </div>
            {#if !server.username}
              <input
                bind:value={resetUsername}
                required
                placeholder="服务器用户名（如 admin）"
                class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)]"
              />
            {/if}
            <input
              bind:value={resetPassword}
              type="password"
              required
              placeholder="输入服务器密码以确认重置"
              class="w-full px-3 py-2 rounded-lg bg-[var(--bg)] border border-[var(--border)] focus:outline-none focus:border-[var(--primary)]"
            />
          </div>

          <div class="flex justify-end gap-2 pt-1">
            <button
              type="button"
              disabled={resettingToken}
              onclick={closeResetTokenModal}
              class="px-4 py-2 rounded-lg border border-[var(--border)]"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={resettingToken || !resetPassword}
              class="px-4 py-2 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium disabled:opacity-50"
            >
              {resettingToken ? '校验并重置中...' : '校验密码并重置'}
            </button>
          </div>
        </form>
      {/if}
    </div>
  </div>
{/if}

<!-- 新建应用一次性 App Token 展示弹窗 -->
{#if createdAppTokenModal}
  <div
    role="presentation"
    onclick={() => (createdAppTokenModal = null)}
    class="fixed inset-0 bg-black/45 z-50 flex items-center justify-center p-4"
  >
    <div
      role="dialog"
      aria-modal="true"
      aria-label="应用创建成功"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
      class="w-full max-w-md bg-[var(--card)] border border-[var(--border)] rounded-2xl shadow-2xl overflow-hidden"
    >
      <div class="px-5 py-3.5 bg-[var(--sidebar)] border-b border-[var(--border)] flex items-center justify-between">
        <h3 class="text-base font-semibold">应用已创建 — {createdAppTokenModal.name}</h3>
        <button
          type="button"
          onclick={() => (createdAppTokenModal = null)}
          class="text-sm text-[var(--muted)] hover:text-[var(--fg)]"
        >
          关闭
        </button>
      </div>
      <div class="p-5 space-y-4 text-sm">
        <div class="p-3 rounded-xl bg-[var(--sidebar)] border border-[var(--success)] text-[var(--success)]">
          该应用的完整 App Token 已自动加密保存至本机系统凭据库；Gotify v3 仅展示这一次，请立即复制用于外部推送脚本。
        </div>
        <div class="p-3 rounded-xl bg-[var(--bg)] border border-[var(--border)] font-mono text-sm break-all select-all">
          {createdAppTokenModal.token}
        </div>
        <div class="flex justify-end gap-2">
          <button
            type="button"
            onclick={handleCopyCreatedToken}
            class="px-4 py-2 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] font-medium hover:opacity-90"
          >
            {copiedCreatedToken ? '✓ 已复制' : '一键复制 App Token'}
          </button>
          <button
            type="button"
            onclick={() => (createdAppTokenModal = null)}
            class="px-4 py-2 rounded-lg border border-[var(--border)] hover:bg-[var(--accent)]"
          >
            完成
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}

<ConfirmModal
  open={Boolean(confirmDialogProps)}
  title={confirmDialogProps?.title ?? ''}
  message={confirmDialogProps?.message ?? ''}
  detail={confirmDialogProps?.detail}
  confirmLabel={confirmDialogProps?.confirmLabel ?? '确认'}
  tone={confirmDialogProps?.tone ?? 'danger'}
  busy={confirmingAction}
  onConfirm={executePendingConfirm}
  onCancel={() => {
    if (!confirmingAction) pendingConfirm = null;
  }}
/>
