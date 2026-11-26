<script lang="ts">
  import { onMount } from 'svelte';
  import { api, formatRelativeTime } from '../api';
  import type { ToastNotificationPayload, ToastQueueState } from '../types';
  import gotifyLogo from '../../assets/gotify-logo.png';

  let items = $state<ToastNotificationPayload[]>([]);
  let activeIndex = $state(0);
  let copied = $state(false);
  let hovered = $state(false);
  let openingMain = $state(false);
  let autoMarkReadOnOtpCopy = $state(true);
  let timer: ReturnType<typeof setTimeout> | null = null;
  let lastTopMsgId: number | null = null;

  let current = $derived(items[activeIndex] ?? items[0] ?? null);

  function playChime() {
    try {
      const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!AudioCtx) return;
      const ctx = new AudioCtx();
      const now = ctx.currentTime;

      const playTone = (freq: number, start: number, duration: number) => {
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = 'sine';
        osc.frequency.setValueAtTime(freq, start);
        gain.gain.setValueAtTime(0.0001, start);
        gain.gain.exponentialRampToValueAtTime(0.08, start + 0.015);
        gain.gain.exponentialRampToValueAtTime(0.0001, start + duration);
        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.start(start);
        osc.stop(start + duration + 0.02);
      };

      playTone(880, now, 0.14);
      playTone(1174.66, now + 0.11, 0.22);
      setTimeout(() => {
        ctx.close().catch(() => {});
      }, 600);
    } catch {
      // 忽略静音或受限环境下的音频异常
    }
  }

  function scheduleClose(ms = 12000) {
    if (timer) clearTimeout(timer);
    if (hovered) return;
    timer = setTimeout(() => {
      api.dismissToast();
    }, ms);
  }

  function applyQueueState(state: ToastQueueState) {
    const nextTopId = state.items[0]?.messageId ?? null;
    const isNewArrival = nextTopId !== null && nextTopId !== lastTopMsgId;
    items = state.items;
    autoMarkReadOnOtpCopy = state.autoMarkReadOnOtpCopy ?? true;
    if (isNewArrival) {
      lastTopMsgId = nextTopId;
      activeIndex = 0;
      copied = false;
      if (state.soundEnabled) {
        playChime();
      }
      scheduleClose(12000);
    } else if (activeIndex >= state.items.length) {
      activeIndex = Math.max(0, state.items.length - 1);
    }
  }

  function prevItem(e: MouseEvent) {
    e.stopPropagation();
    if (items.length <= 1) return;
    activeIndex = (activeIndex - 1 + items.length) % items.length;
    copied = false;
  }

  function nextItem(e: MouseEvent) {
    e.stopPropagation();
    if (items.length <= 1) return;
    activeIndex = (activeIndex + 1) % items.length;
    copied = false;
  }

  async function handleDismissCurrent(e: MouseEvent) {
    e.stopPropagation();
    if (!current) {
      await api.dismissToast();
      return;
    }
    const next = await api.dismissToastItem(current.messageId);
    applyQueueState(next);
  }

  async function handleCopyOtp(e: MouseEvent) {
    e.stopPropagation();
    if (!current?.otpCode) return;
    const targetId = current.messageId;
    await api.copyToClipboard(current.otpCode);
    if (autoMarkReadOnOtpCopy && targetId > 0) {
      await api.setMessageRead(targetId, true).catch(() => {});
    }
    copied = true;
    setTimeout(async () => {
      const next = await api.dismissToastItem(targetId);
      applyQueueState(next);
    }, 900);
  }

  async function handleMarkReadDismiss(e: MouseEvent) {
    e.stopPropagation();
    if (!current || current.messageId <= 0) return;
    const targetId = current.messageId;
    await api.setMessageRead(targetId, true).catch(() => {});
    const next = await api.dismissToastItem(targetId);
    applyQueueState(next);
  }

  async function handleOpenMain() {
    if (!current || openingMain) return;
    openingMain = true;
    try {
      await api.openMainWithMessage(current.messageId);
    } finally {
      openingMain = false;
    }
  }

  onMount(() => {
    api.getToastQueue().then((state) => {
      if (state.items.length > 0) {
        applyQueueState(state);
      }
    });

    let unlisten: (() => void) | undefined;
    api.onToastQueue((next) => {
      applyQueueState(next);
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      if (timer) clearTimeout(timer);
      unlisten?.();
    };
  });
</script>

<div
  role="region"
  aria-label="桌面消息提醒"
  onmouseenter={() => {
    hovered = true;
    if (timer) clearTimeout(timer);
  }}
  onmouseleave={() => {
    hovered = false;
    scheduleClose(4500);
  }}
  class="h-screen w-screen bg-[var(--card)] text-[var(--fg)] border border-[var(--border)] flex flex-col justify-between p-3.5 select-none overflow-hidden"
>
  {#if current}
    <div class="flex items-center justify-between gap-2">
      <div class="flex items-center gap-2 min-w-0">
        <img src={gotifyLogo} alt="Gotify" class="w-5 h-5 object-contain shrink-0" />
        <span class="text-sm font-semibold truncate">{current.appName}</span>
        <span class="text-xs px-1.5 py-0.5 rounded bg-[var(--sidebar)] border border-[var(--border)] text-[var(--muted)] shrink-0">
          {current.serverName}
        </span>
        <span class="text-xs text-[var(--muted)] shrink-0">优先级 {current.priority}</span>
      </div>
      <div class="flex items-center gap-1 shrink-0">
        {#if items.length > 1}
          <button
            type="button"
            title="上一条"
            onclick={prevItem}
            class="px-1.5 py-0.5 rounded hover:bg-[var(--accent)] text-sm text-[var(--muted)] hover:text-[var(--fg)]"
          >
            ‹
          </button>
          <span class="text-xs text-[var(--muted)] font-mono px-0.5">
            {activeIndex + 1}/{items.length}
          </span>
          <button
            type="button"
            title="下一条"
            onclick={nextItem}
            class="px-1.5 py-0.5 rounded hover:bg-[var(--accent)] text-sm text-[var(--muted)] hover:text-[var(--fg)]"
          >
            ›
          </button>
          <button
            type="button"
            title="关闭全部提醒"
            onclick={() => api.dismissToast()}
            class="text-xs px-1.5 py-0.5 rounded hover:bg-[var(--accent)] text-[var(--muted)] hover:text-[var(--fg)]"
          >
            全部关闭
          </button>
        {/if}
        <button
          type="button"
          title="关闭当前提醒"
          onclick={handleDismissCurrent}
          class="px-2 py-0.5 rounded hover:bg-[var(--accent)] text-sm text-[var(--muted)] hover:text-[var(--fg)]"
        >
          ✕
        </button>
      </div>
    </div>

    <div
      role="button"
      tabindex="0"
      onclick={handleOpenMain}
      onkeydown={(e) => e.key === 'Enter' && handleOpenMain()}
      class="flex-1 py-2 cursor-pointer space-y-1 min-h-0 overflow-hidden"
    >
      <div class="text-[15px] font-semibold truncate">
        {current.title || '(无标题)'}
      </div>
      <div class="text-sm text-[var(--muted)] line-clamp-2 leading-snug">
        {current.message}
      </div>
    </div>

    <div class="flex items-center justify-between gap-2 pt-2 border-t border-[var(--border)]">
      <span class="text-xs text-[var(--muted)] truncate">
        {formatRelativeTime(current.createdAt)} · {current.messageId > 0 ? '点击消息可打开详情' : '系统测试弹窗'}
      </span>
      <div class="flex items-center gap-1.5 shrink-0">
        {#if current.messageId > 0}
          <button
            type="button"
            title="标为已读并关闭"
            onclick={handleMarkReadDismiss}
            class="px-2.5 py-1.5 rounded-lg bg-[var(--sidebar)] border border-[var(--border)] text-xs text-[var(--muted)] hover:text-[var(--fg)] hover:bg-[var(--accent)] transition"
          >
            已读
          </button>
        {/if}
        {#if current.otpCode}
          <button
            type="button"
            onclick={handleCopyOtp}
            class="px-3 py-1.5 rounded-lg bg-[var(--primary)] text-[var(--primary-fg)] text-sm font-semibold hover:opacity-90 transition"
          >
            {copied ? `✓ 已复制 ${current.otpCode}` : `复制验证码 ${current.otpCode}`}
          </button>
        {:else}
          <button
            type="button"
            onclick={handleOpenMain}
            class="px-3 py-1 rounded-lg bg-[var(--sidebar)] border border-[var(--border)] text-sm hover:bg-[var(--accent)]"
          >
            查看详情
          </button>
        {/if}
      </div>
    </div>
  {:else}
    <div class="h-full flex items-center justify-center text-sm text-[var(--muted)]">
      正在加载通知...
    </div>
  {/if}
</div>
