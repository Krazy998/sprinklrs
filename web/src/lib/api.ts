import type { ControllerSnapshot } from './types';

export async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    credentials: 'same-origin',
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers ?? {}),
    },
    ...init,
  });
  if (!res.ok) {
    let message = `HTTP ${res.status}`;
    try {
      const data = await res.json();
      if (data?.error) message = data.error;
    } catch {
      // ignore non-JSON error
    }
    throw new Error(message);
  }
  if (res.status === 204) {
    return undefined as T;
  }
  return res.json() as Promise<T>;
}

export function formatDuration(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const hrs = Math.floor(s / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (hrs > 0) return `${hrs}h ${mins}m`;
  if (mins > 0) return `${mins}m ${rem.toString().padStart(2, '0')}s`;
  return `${rem}s`;
}

export function connectStatusSocket(
  onSnapshot: (snap: ControllerSnapshot) => void,
  onStateChange: (connected: boolean) => void
): () => void {
  let closed = false;
  let ws: WebSocket | null = null;
  let retryMs = 1000;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function open() {
    if (closed) return;
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    ws = new WebSocket(`${proto}//${location.host}/api/ws`);
    ws.onopen = () => {
      retryMs = 1000;
      onStateChange(true);
    };
    ws.onmessage = (ev) => {
      try {
        onSnapshot(JSON.parse(ev.data) as ControllerSnapshot);
      } catch {
        // ignore malformed frame
      }
    };
    ws.onclose = () => {
      onStateChange(false);
      if (!closed) {
        timer = setTimeout(open, retryMs);
        retryMs = Math.min(retryMs * 2, 10000);
      }
    };
    ws.onerror = () => {
      ws?.close();
    };
  }

  open();

  return () => {
    closed = true;
    if (timer) clearTimeout(timer);
    ws?.close();
  };
}
