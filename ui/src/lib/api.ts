import type { components as ApiComponents } from "@/generated/api-gateway";
import type { components as MlComponents } from "@/generated/ml-service";
import type { components as StudioComponents } from "@/generated/factory-control";
import { encodeBlobKeyPath } from "@/lib/encoding";
// DEMO_BEGIN
import type { components as DemoComponents } from "@/generated/scaffold-demo";
// DEMO_END

export type DependencyStatus = ApiComponents["schemas"]["DependencyStatus"];
export type HealthStatus = ApiComponents["schemas"]["HealthStatus"];
export type ServiceNames = ApiComponents["schemas"]["ServiceNamesDto"];
export type PlatformMeta = ApiComponents["schemas"]["PlatformMetaDto"];
export type ItemDto = ApiComponents["schemas"]["ItemDto"];
export type ItemPageDto = ApiComponents["schemas"]["ItemPageDto"];
export type CreateItemRequest = ApiComponents["schemas"]["CreateItemRequest"];
export type AuthStatus = ApiComponents["schemas"]["AuthStatusDto"];
export type AuditEntryDto = ApiComponents["schemas"]["AuditEntryDto"];
export type TrashRecordDto = ApiComponents["schemas"]["TrashRecordDto"];
export type RestoreTrashResponse = ApiComponents["schemas"]["RestoreTrashResponse"];
export type JobDto = ApiComponents["schemas"]["JobDto"];
export type JobRunDto = ApiComponents["schemas"]["JobRunDto"];
export type CreateJobRequest = ApiComponents["schemas"]["CreateJobRequest"];
export type JobCancelResponse = ApiComponents["schemas"]["JobCancelResponse"];
export type BlobListDto = ApiComponents["schemas"]["BlobListDto"];
export type BlobObjectDto = ApiComponents["schemas"]["BlobObjectDto"];
export type PutBlobRequest = ApiComponents["schemas"]["PutBlobRequest"];

export type EmbedResponse = MlComponents["schemas"]["EmbedResponse"];
export type SimilarityResponse = MlComponents["schemas"]["SimilarityResponse"];
export type ModelsResponse = MlComponents["schemas"]["ModelsResponse"];

export type StudioStatus = StudioComponents["schemas"]["StudioStatusDto"];
export type DoctorCheckDto = StudioComponents["schemas"]["DoctorCheckDto"];
export type StudioDoctorDto = StudioComponents["schemas"]["StudioDoctorDto"];
export type BlueprintDto = StudioComponents["schemas"]["BlueprintDto"];
export type SpecDraftResponse = StudioComponents["schemas"]["SpecDraftResponse"];
export type SpecFilePreviewDto = StudioComponents["schemas"]["SpecFilePreviewDto"];
export type SpecPreviewResponse = StudioComponents["schemas"]["SpecPreviewResponse"];
export type SpecApplyResponse = StudioComponents["schemas"]["SpecApplyResponse"];
export type TimeMachineDto = StudioComponents["schemas"]["TimeMachineDto"];
export type IncidentsResponse = StudioComponents["schemas"]["IncidentsResponse"];
export type SelfHealResponse = StudioComponents["schemas"]["SelfHealResponse"];
export type IntegrationsDto = StudioComponents["schemas"]["IntegrationsDto"];

// DEMO_BEGIN
export type DemoStepResult = DemoComponents["schemas"]["DemoStepResult"];
export type DemoE2eResponse = DemoComponents["schemas"]["DemoE2eResponse"];
export type DemoJobDto = DemoComponents["schemas"]["JobDto"];
export type DemoCreateJobPayload = DemoComponents["schemas"]["CreateJobRequest"];
export type DemoAlertResponse = DemoComponents["schemas"]["DemoAlertResponse"];
// DEMO_END
// FACTORY_ANCHOR:api_types

export async function requestJson<T>(
  url: string,
  init?: RequestInit & { timeoutMs?: number },
): Promise<T> {
  const { timeoutMs = 30_000, headers: customHeaders, body, signal, ...rest } = init ?? {};
  const headers: Record<string, string> = {};
  if (body !== undefined && body !== null) {
    headers["Content-Type"] = "application/json";
  }
  if (customHeaders) {
    new Headers(customHeaders).forEach((value, key) => {
      headers[key] = value;
    });
  }
  const effectiveSignal =
    signal ?? (typeof AbortSignal !== "undefined" && "timeout" in AbortSignal ? AbortSignal.timeout(timeoutMs) : undefined);

  const res = await fetch(url, {
    credentials: "include",
    headers,
    body,
    signal: effectiveSignal,
    ...rest,
  });
  if (!res.ok) {
    if (
      res.status === 401 &&
      typeof window !== "undefined" &&
      !url.startsWith("/api/v1/auth/me") &&
      !url.startsWith("/api/v1/auth/login")
    ) {
      window.dispatchEvent(new CustomEvent("app:unauthorized"));
    }
    let message = `Request failed (${res.status})`;
    try {
      const errBody = (await res.json()) as { message?: string };
      if (errBody.message) message = errBody.message;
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
  createItem: (payload: CreateItemRequest) =>
    requestJson<ItemDto>("/api/v1/items", { method: "POST", body: JSON.stringify(payload) }),
  updateItem: (id: string, payload: CreateItemRequest) =>
    requestJson<ItemDto>(`/api/v1/items/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(payload),
    }),
  deleteItem: (id: string) =>
    requestJson<void>(`/api/v1/items/${encodeURIComponent(id)}`, { method: "DELETE" }),
  exportItems: async (format: "csv" | "json" | "ndjson") => {
    const res = await fetch(`/api/v1/items/export?format=${format}`, { credentials: "include" });
    if (!res.ok) {
      throw new Error(`Export failed (${res.status})`);
    }
    const blob = await res.blob();
    const disp = res.headers.get("content-disposition") ?? "";
    const match = disp.match(/filename="?([^";]+)"?/i);
    const filename = match?.[1] ?? `items.${format}`;
    const exportedRows = Number(res.headers.get("x-exported-rows") ?? "0");
    return { blob, filename, exportedRows };
  },
  listAudit: (limit = 25) => requestJson<AuditEntryDto[]>(`/api/v1/audit?limit=${limit}`),
  listTrash: (limit = 25) => requestJson<TrashRecordDto[]>(`/api/v1/trash?limit=${limit}`),
  restoreTrash: (id: string) =>
    requestJson<RestoreTrashResponse>(`/api/v1/trash/${encodeURIComponent(id)}/restore`, {
      method: "POST",
    }),
  listJobs: () => requestJson<JobDto[]>("/api/v1/jobs"),
  createJob: (payload: CreateJobRequest) =>
    requestJson<JobDto>("/api/v1/jobs", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  cancelJob: (id: string) =>
    requestJson<JobCancelResponse>(`/api/v1/jobs/${encodeURIComponent(id)}/cancel`, {
      method: "POST",
    }),
  listJobRuns: (id: string) =>
    requestJson<JobRunDto[]>(`/api/v1/jobs/${encodeURIComponent(id)}/runs`),
  listBlobs: () => requestJson<BlobListDto>("/api/v1/blobs"),
  uploadBlob: (key: string, contentBase64: string) =>
    requestJson<BlobObjectDto>("/api/v1/blobs", {
      method: "POST",
      body: JSON.stringify({ key, content_base64: contentBase64 } satisfies PutBlobRequest),
    }),
  getBlob: (key: string) =>
    requestJson<BlobObjectDto>(`/api/v1/blobs/${encodeBlobKeyPath(key)}`),
  deleteBlob: (key: string) =>
    requestJson<void>(`/api/v1/blobs/${encodeBlobKeyPath(key)}`, { method: "DELETE" }),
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
  demoListJobs: () => requestJson<DemoJobDto[]>("/demo/api/v1/demo/jobs"),
  demoCreateJob: (payload: DemoCreateJobPayload) =>
    requestJson<DemoJobDto>("/demo/api/v1/demo/jobs", {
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
  studioStatus: () => requestJson<StudioStatus>("/studio-api/api/v1/studio/status"),
  studioDoctor: () => requestJson<StudioDoctorDto>("/studio-api/api/v1/studio/doctor"),
  studioBlueprints: () => requestJson<BlueprintDto[]>("/studio-api/api/v1/studio/blueprints"),
  studioDraftSpec: (prompt: string) =>
    requestJson<SpecDraftResponse>("/studio-api/api/v1/studio/specs/draft", {
      method: "POST",
      timeoutMs: 130_000,
      body: JSON.stringify({ prompt }),
    }),
  studioPreviewSpec: (yaml: string, layers: string[] = []) =>
    requestJson<SpecPreviewResponse>("/studio-api/api/v1/studio/specs/preview", {
      method: "POST",
      body: JSON.stringify({ yaml, layers }),
    }),
  studioApplySpec: (yaml: string, saveSpecFile = true, layers: string[] = []) =>
    requestJson<SpecApplyResponse>("/studio-api/api/v1/studio/specs/apply", {
      method: "POST",
      body: JSON.stringify({ yaml, save_spec_file: saveSpecFile, layers }),
    }),
  studioUncompileSpec: (yaml: string) =>
    requestJson<SpecApplyResponse>("/studio-api/api/v1/studio/specs/uncompile", {
      method: "POST",
      body: JSON.stringify({ yaml, save_spec_file: false, layers: [] }),
    }),
  studioTimeMachine: () => requestJson<TimeMachineDto>("/studio-api/api/v1/studio/timemachine"),
  studioIncidents: () =>
    requestJson<IncidentsResponse>("/studio-api/api/v1/studio/health/incidents"),
  studioSelfHeal: (action: string, targetId?: string) =>
    requestJson<SelfHealResponse>("/studio-api/api/v1/studio/self-heal", {
      method: "POST",
      body: JSON.stringify({ action, target_id: targetId }),
    }),
  studioIntegrations: () =>
    requestJson<IntegrationsDto>("/studio-api/api/v1/studio/integrations"),
  // FACTORY_ANCHOR:api_methods
};
