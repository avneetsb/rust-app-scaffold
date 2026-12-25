import type { components as ApiComponents } from "@/generated/api-gateway";
import type { components as MlComponents } from "@/generated/ml-service";
// DEMO_BEGIN
import type { components as DemoComponents } from "@/generated/scaffold-demo";
// DEMO_END

export type DependencyStatus = ApiComponents["schemas"]["DependencyStatus"];
export type HealthStatus = ApiComponents["schemas"]["HealthStatus"];
export type ServiceNames = ApiComponents["schemas"]["ServiceNamesDto"];
export type PlatformMeta = ApiComponents["schemas"]["PlatformMetaDto"];
export type ItemDto = ApiComponents["schemas"]["ItemDto"];
export type ItemPageDto = ApiComponents["schemas"]["ItemPageDto"];
export type AuthStatus = ApiComponents["schemas"]["AuthStatusDto"];
export type EmbedResponse = MlComponents["schemas"]["EmbedResponse"];
export type SimilarityResponse = MlComponents["schemas"]["SimilarityResponse"];
export type ModelsResponse = MlComponents["schemas"]["ModelsResponse"];

// DEMO_BEGIN
export type DemoStepResult = DemoComponents["schemas"]["DemoStepResult"];
export type DemoE2eResponse = DemoComponents["schemas"]["DemoE2eResponse"];
export type JobDto = DemoComponents["schemas"]["JobDto"];
export type CreateJobPayload = DemoComponents["schemas"]["CreateJobRequest"];
export type DemoAlertResponse = DemoComponents["schemas"]["DemoAlertResponse"];
// DEMO_END
// FACTORY_ANCHOR:api_types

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
    const res = await fetch("/readyz", { credentials: "include" });
    try {
      const body = (await res.json()) as HealthStatus;
      if (body && typeof body.status === "string" && Array.isArray(body.checks)) {
        return body;
      }
    } catch {
      // fall through to status error
    }
    if (!res.ok) {
      throw new Error(`Readiness check failed (${res.status})`);
    }
    throw new Error("Invalid readiness response payload");
  },
  listItems: (page = 1, perPage = 20) =>
    requestJson<ItemPageDto>(`/api/v1/items?page=${page}&per_page=${perPage}`),
  createItem: (payload: ApiComponents["schemas"]["CreateItemRequest"]) =>
    requestJson<ItemDto>("/api/v1/items", { method: "POST", body: JSON.stringify(payload) }),
  deleteItem: (id: string) =>
    requestJson<void>(`/api/v1/items/${encodeURIComponent(id)}`, { method: "DELETE" }),
  listModels: () => requestJson<ModelsResponse>("/ml/api/v1/models"),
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
  metricsText: async (): Promise<string> => {
    const res = await fetch("/metrics", { credentials: "include" });
    if (!res.ok) {
      throw new Error(`Failed to fetch metrics (${res.status})`);
    }
    return res.text();
  },
  // DEMO_BEGIN
  demoRunE2e: () => requestJson<DemoE2eResponse>("/demo/api/v1/demo/run-e2e", { method: "POST" }),
  demoListJobs: () => requestJson<JobDto[]>("/demo/api/v1/demo/jobs"),
  demoCreateJob: (payload: CreateJobPayload) =>
    requestJson<JobDto>("/demo/api/v1/demo/jobs", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  demoCancelJob: (id: string) =>
    requestJson<DemoComponents["schemas"]["JobCancelResponse"]>(
      `/demo/api/v1/demo/jobs/${encodeURIComponent(id)}/cancel`,
      { method: "POST" },
    ),
  demoSetAlert: (active: boolean) =>
    requestJson<DemoAlertResponse>("/demo/api/v1/demo/alert", {
      method: "POST",
      body: JSON.stringify({ active }),
    }),
  // DEMO_END
  // FACTORY_ANCHOR:api_methods
};
