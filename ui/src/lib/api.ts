export interface DependencyStatus {
  name: string;
  ok: boolean;
  detail: string | null;
}

export interface HealthStatus {
  service: string;
  status: string;
  checks: DependencyStatus[];
}

export interface ServiceNames {
  api_gateway: string;
  event_worker: string;
  ml_service: string;
  migrator: string;
  ui: string;
  scaffold_demo: string;
}

export interface PlatformMeta {
  project_name: string;
  service_name: string;
  environment: string;
  services: ServiceNames;
}

export interface ItemDto {
  id: string;
  name: string;
  description: string;
  metadata: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface ItemPageDto {
  items: ItemDto[];
  page: number;
  per_page: number;
  total: number;
}

export interface EmbedResponse {
  model: string;
  dimension: number;
  embedding: number[];
}

export interface SimilarityResponse {
  cosine_similarity: number;
}

export interface AuthStatus {
  authenticated: boolean;
  subject: string;
  method: string;
}

// DEMO_BEGIN
export interface DemoStepResult {
  component: string;
  ok: boolean;
  latency_ms: number;
  detail: string;
}

export interface DemoE2eResponse {
  service: string;
  correlation_id: string;
  all_passed: boolean;
  total_ms: number;
  steps: DemoStepResult[];
}

export interface JobDto {
  id: string;
  name: string;
  kind: string;
  status: string;
  schedule: string;
  progress_pct: number;
  progress_message: string;
  attempts: number;
  max_attempts: number;
  cancel_requested: boolean;
  last_error: string | null;
  next_run_at: string | null;
  last_run_at: string | null;
}

export interface CreateJobPayload {
  name: string;
  kind: string;
  schedule_type: "once" | "interval" | "cron";
  interval_secs?: number;
  cron_expr?: string;
  payload?: Record<string, unknown>;
  max_attempts?: number;
}
// DEMO_END

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    credentials: "include",
    headers: { "Content-Type": "application/json", ...(init?.headers ?? {}) },
    ...init,
  });
  if (!res.ok) {
    let message = `Request failed (${res.status})`;
    try {
      const body = (await res.json()) as { message?: string };
      if (body.message) message = body.message;
    } catch {
      // keep default status message
    }
    throw new Error(message);
  }
  if (res.status === 204) return undefined as T;
  return (await res.json()) as T;
}

export const api = {
  login: (username: string, password: string) =>
    requestJson<AuthStatus>("/api/v1/auth/login", {
      method: "POST",
      body: JSON.stringify({ username, password }),
    }),
  logout: () => requestJson<void>("/api/v1/auth/logout", { method: "POST" }),
  me: () => requestJson<AuthStatus>("/api/v1/auth/me"),
  meta: () => requestJson<PlatformMeta>("/api/v1/meta"),
  readyz: async (): Promise<HealthStatus> => {
    const res = await fetch("/readyz");
    return (await res.json()) as HealthStatus;
  },
  listItems: (page = 1, perPage = 20) =>
    requestJson<ItemPageDto>(`/api/v1/items?page=${page}&per_page=${perPage}`),
  createItem: (payload: { name: string; description: string; metadata?: Record<string, unknown> }) =>
    requestJson<ItemDto>("/api/v1/items", { method: "POST", body: JSON.stringify(payload) }),
  deleteItem: (id: string) =>
    requestJson<void>(`/api/v1/items/${encodeURIComponent(id)}`, { method: "DELETE" }),
  listModels: () => requestJson<{ models: string[] }>("/ml/api/v1/models"),
  embed: (text: string, model?: string) =>
    requestJson<EmbedResponse>("/ml/api/v1/embed", {
      method: "POST",
      body: JSON.stringify({ text, model }),
    }),
  similarity: (a: number[], b: number[]) =>
    requestJson<SimilarityResponse>("/ml/api/v1/similarity", {
      method: "POST",
      body: JSON.stringify({ a, b }),
    }),
  openApi: (path: "/openapi.json" | "/openapi/ml.json") =>
    requestJson<Record<string, unknown>>(path),
  metricsText: async () => (await fetch("/metrics")).text(),
  // DEMO_BEGIN
  demoRunE2e: () => requestJson<DemoE2eResponse>("/demo/api/v1/demo/run-e2e", { method: "POST" }),
  demoListJobs: () => requestJson<JobDto[]>("/demo/api/v1/demo/jobs"),
  demoCreateJob: (payload: CreateJobPayload) =>
    requestJson<JobDto>("/demo/api/v1/demo/jobs", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  demoCancelJob: (id: string) =>
    requestJson<{ id: string; cancelled: boolean }>(
      `/demo/api/v1/demo/jobs/${encodeURIComponent(id)}/cancel`,
      { method: "POST" },
    ),
  demoSetAlert: (active: boolean) =>
    requestJson<{ alert_name: string; active: boolean; gauge_value: number }>(
      "/demo/api/v1/demo/alert",
      {
        method: "POST",
        body: JSON.stringify({ active }),
      },
    ),
  // DEMO_END
};
