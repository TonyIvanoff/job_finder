// Toast messages (spec §11: bottom right, 6 s). Text only.

/** How long a toast stays. */
export const TOAST_MS = 6000;

/** One toast. */
export interface Toast {
  id: number;
  text: string;
  kind: 'info' | 'error';
}

/** The toasts on screen. */
export const toasts = $state<Toast[]>([]);

let nextId = 1;

/** Remove a toast. */
export function dismiss(id: number): void {
  const i = toasts.findIndex((t) => t.id === id);
  if (i >= 0) toasts.splice(i, 1);
}

/** Show a toast for [`TOAST_MS`]. */
export function toast(text: string, kind: Toast['kind'] = 'info'): number {
  const id = nextId++;
  toasts.push({ id, text, kind });
  setTimeout(() => dismiss(id), TOAST_MS);
  return id;
}
