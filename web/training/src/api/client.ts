declare module '@tanstack/svelte-query' {
  interface Register {
    mutationMeta: {
      credentials?: boolean;
    };
  }
}

export class ApiError extends Error {
  readonly status: number;
  /** The server's reason, for a request it turned down as bad. */
  readonly reason: string | null;

  constructor(status: number, reason: string | null = null) {
    super(`Request failed (${status})`);
    this.name = 'ApiError';
    this.status = status;
    this.reason = reason;
  }
}

/** The server's reason for turning a request down, if it gave one. */
export function rejectionReason(error: unknown): string | null {
  return error instanceof ApiError ? error.reason : null;
}

export function isUnauthorized(error: unknown): boolean {
  return error instanceof ApiError && error.status === 401;
}

type RequestOptions = {
  method?: 'GET' | 'POST' | 'PUT' | 'DELETE';
  body?: unknown;
};

function serverUrl(): string {
  const url = import.meta.env.VITE_SERVER_URL ?? '';
  return url.endsWith('/') ? url.slice(0, -1) : url;
}

export async function request<T>(
  path: string,
  options: RequestOptions = {},
): Promise<T> {
  const response = await fetch(`${serverUrl()}${path}`, {
    method: options.method ?? 'GET',
    credentials: 'include',
    headers:
      options.body === undefined
        ? undefined
        : { 'Content-Type': 'application/json' },
    body: options.body === undefined ? undefined : JSON.stringify(options.body),
  });
  if (!response.ok) {
    throw new ApiError(response.status, await reasonOf(response));
  }
  if (response.status === 204) {
    return undefined as T;
  }
  const text = await response.text();
  if (text === '') {
    return undefined as T;
  }
  return JSON.parse(text) as T;
}

async function reasonOf(response: Response): Promise<string | null> {
  if (response.status !== 400) {
    return null;
  }
  try {
    const body: unknown = await response.json();
    return typeof body === 'string' ? body : null;
  } catch {
    return null;
  }
}
