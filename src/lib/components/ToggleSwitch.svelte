<script lang="ts">
  interface Props {
    checked: boolean;
    disabled?: boolean;
    ariaLabel?: string;
    onchange?: (next: boolean) => void;
  }

  let {
    checked = $bindable(false),
    disabled = false,
    ariaLabel,
    onchange
  }: Props = $props();

  function toggle() {
    if (disabled) return;
    checked = !checked;
    onchange?.(checked);
  }
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={ariaLabel}
  {disabled}
  onclick={toggle}
  class={`relative inline-flex h-5.5 w-10 shrink-0 cursor-pointer items-center rounded-full border border-transparent transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--primary)]/40 disabled:cursor-not-allowed disabled:opacity-50 ${
    checked ? 'bg-[var(--primary)]' : 'bg-[var(--border)]'
  }`}
>
  <span
    class={`pointer-events-none inline-block h-4 w-4 transform rounded-full bg-white shadow-sm transition-transform duration-150 ${
      checked ? 'translate-x-5' : 'translate-x-0.5'
    }`}
  ></span>
</button>
