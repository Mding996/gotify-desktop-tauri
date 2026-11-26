<script lang="ts">
  interface Props {
    open: boolean;
    title: string;
    message: string;
    detail?: string;
    confirmLabel?: string;
    cancelLabel?: string;
    tone?: 'danger' | 'warning';
    busy?: boolean;
    onConfirm: () => void | Promise<void>;
    onCancel: () => void;
  }

  let {
    open,
    title,
    message,
    detail,
    confirmLabel = '确认',
    cancelLabel = '取消',
    tone = 'danger',
    busy = false,
    onConfirm,
    onCancel
  }: Props = $props();

  function handleKeydown(e: KeyboardEvent) {
    if (open && e.key === 'Escape' && !busy) {
      onCancel();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <div
    role="presentation"
    onclick={() => !busy && onCancel()}
    class="fixed inset-0 bg-black/45 z-50 flex items-center justify-center p-4"
  >
    <div
      role="dialog"
      aria-modal="true"
      aria-label={title}
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
      class="w-full max-w-md bg-[var(--card)] border border-[var(--border)] rounded-2xl shadow-2xl overflow-hidden"
    >
      <div class="px-5 py-3.5 bg-[var(--sidebar)] border-b border-[var(--border)] flex items-center justify-between">
        <h3 class="text-base font-semibold">{title}</h3>
        <button
          type="button"
          disabled={busy}
          onclick={onCancel}
          class="text-sm text-[var(--muted)] hover:text-[var(--fg)] disabled:opacity-50"
        >
          关闭
        </button>
      </div>

      <div class="p-5 space-y-4 text-sm">
        <p class="leading-relaxed">{message}</p>

        {#if detail}
          <div
            class={`p-3 rounded-xl bg-[var(--sidebar)] border text-xs leading-relaxed ${
              tone === 'danger'
                ? 'border-[var(--error)] text-[var(--error)]'
                : 'border-[var(--warning)] text-[var(--warning)]'
            }`}
          >
            {detail}
          </div>
        {/if}

        <div class="flex justify-end gap-2 pt-1">
          <button
            type="button"
            disabled={busy}
            onclick={onCancel}
            class="px-4 py-2 rounded-lg border border-[var(--border)] hover:bg-[var(--accent)] disabled:opacity-50"
          >
            {cancelLabel}
          </button>
          <button
            type="button"
            disabled={busy}
            onclick={onConfirm}
            class={`px-4 py-2 rounded-lg text-white font-medium hover:opacity-90 disabled:opacity-60 transition ${
              tone === 'danger' ? 'bg-[var(--error)]' : 'bg-[var(--warning)]'
            }`}
          >
            {busy ? '处理中...' : confirmLabel}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}
