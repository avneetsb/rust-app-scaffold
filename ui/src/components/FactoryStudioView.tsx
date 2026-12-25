import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Bell,
  CheckCircle2,
  Copy,
  Database,
  FileCode2,
  GitBranch,
  HeartPulse,
  Layers,
  Play,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Wand2,
  Wrench,
} from "lucide-react";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input, Textarea } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  api,
  type BlueprintDto,
  type HealthStatus,
  type IncidentsResponse,
  type IntegrationsDto,
  type SelfHealResponse,
  type SpecApplyResponse,
  type SpecDraftResponse,
  type SpecPreviewResponse,
  type StudioStatus,
  type TimeMachineDto,
} from "@/lib/api";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/**
 * Interactive **Factory Studio** view backed by the opt-in `factory-control` sidecar
 * (`--profile studio`, disabled in production). Gracefully falls back to offline spec
 * building and plain-English health status when `factory-control` is not running.
 */
export function FactoryStudioView({ health }: { health: HealthStatus | null }) {
  const [featureName, setFeatureName] = useState("expense");
  const [fields, setFields] = useState("title:string,amount_cents:i64,category:string");
  const [includeJob, setIncludeJob] = useState(true);
  const [includeSearch, setIncludeSearch] = useState(true);
  const [copied, setCopied] = useState(false);

  // Live control plane state
  const [studioOnline, setStudioOnline] = useState<boolean | null>(null);
  const [studioStatus, setStudioStatus] = useState<StudioStatus | null>(null);
  const [blueprints, setBlueprints] = useState<BlueprintDto[]>([]);
  const [timeMachine, setTimeMachine] = useState<TimeMachineDto | null>(null);
  const [incidents, setIncidents] = useState<IncidentsResponse | null>(null);
  const [integrations, setIntegrations] = useState<IntegrationsDto | null>(null);
  const [refreshing, setRefreshing] = useState(false);

  // Spec editor & compiler preview/apply state
  const [specYaml, setSpecYaml] = useState("");
  const [draftPrompt, setDraftPrompt] = useState("");
  const [draftMeta, setDraftMeta] = useState<SpecDraftResponse | null>(null);
  const [preview, setPreview] = useState<SpecPreviewResponse | null>(null);
  const [applyResult, setApplyResult] = useState<SpecApplyResponse | null>(null);
  const [healResult, setHealResult] = useState<SelfHealResponse | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const safeSlug = useMemo(
    () =>
      featureName
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9_]+/g, "_")
        .replace(/^_+|_+$/g, "") || "entity",
    [featureName],
  );

  const generatedYaml = useMemo(() => {
    const parsedFields = fields
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean)
      .map((pair) => {
        const [nameRaw, typeRaw] = pair.split(":");
        const name = (nameRaw ?? "title").trim().toLowerCase().replace(/[^a-z0-9_]+/g, "_") || "field";
        const type = (typeRaw ?? "string").trim().toLowerCase();
        return `  - name: ${name}\n    type: ${type}`;
      });
    const jobBlock = includeJob
      ? [
          `jobs:`,
          `  - name: nightly_${safeSlug}_summary`,
          `    schedule: cron`,
          `    cron_expr: "0 0 8 * * *"`,
          `    description: Nightly summary for ${safeSlug}.`,
        ]
      : [];
    return [
      `---`,
      `version: 1`,
      `entity: ${safeSlug}`,
      `description: Personal ${safeSlug} tracker.`,
      `fields:`,
      ...(parsedFields.length > 0 ? parsedFields : [`  - name: title\n    type: string`]),
      `searchable: ${includeSearch}`,
      `embeddable: false`,
      `api:`,
      `  enabled: true`,
      `  cached: true`,
      `  publish_events: true`,
      `  routes: [list, get, create, update, delete]`,
      ...jobBlock,
      `ui:`,
      `  enabled: true`,
      `  title: ${safeSlug.charAt(0).toUpperCase()}${safeSlug.slice(1)}s`,
    ].join("\n");
  }, [safeSlug, fields, includeJob, includeSearch]);

  const cliSnippet = useMemo(
    () =>
      [
        `cargo factory snapshot --label before-${safeSlug}`,
        `cargo factory validate-spec --spec specs/${safeSlug}.yaml`,
        `cargo factory generate --spec specs/${safeSlug}.yaml --apply`,
        `cargo factory openapi-export && cargo factory codegen-ts && cargo factory verify --json`,
      ].join("\n"),
    [safeSlug],
  );

  const loadStudio = useCallback(async () => {
    setRefreshing(true);
    try {
      const status = await api.studioStatus();
      setStudioStatus(status);
      setStudioOnline(true);

      const [bpRes, tmRes, incRes, intRes] = await Promise.allSettled([
        api.studioBlueprints(),
        api.studioTimeMachine(),
        api.studioIncidents(),
        api.studioIntegrations(),
      ]);
      if (bpRes.status === "fulfilled") {
        setBlueprints(bpRes.value);
        setSpecYaml((prev) => prev || bpRes.value[0]?.yaml || "");
      }
      if (tmRes.status === "fulfilled") setTimeMachine(tmRes.value);
      if (incRes.status === "fulfilled") setIncidents(incRes.value);
      if (intRes.status === "fulfilled") setIntegrations(intRes.value);
    } catch {
      setStudioOnline(false);
      setStudioStatus(null);
    } finally {
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void loadStudio();
  }, [loadStudio]);

  const activeYaml = specYaml || generatedYaml;
  const degraded = (health?.checks ?? []).filter((c) => !c.ok);

  const handleCopyCli = async () => {
    await navigator.clipboard.writeText(cliSnippet);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1800);
  };

  const handleDraftSpec = async () => {
    if (!draftPrompt.trim()) {
      setActionError("Enter a plain-English description before drafting a spec.");
      return;
    }
    setBusy(true);
    setActionError(null);
    setPreview(null);
    setApplyResult(null);
    try {
      const drafted = await api.studioDraftSpec(draftPrompt.trim());
      setDraftMeta(drafted);
      setSpecYaml(drafted.yaml);
    } catch (err) {
      setActionError(err instanceof Error ? err.message : "Draft spec failed");
    } finally {
      setBusy(false);
    }
  };

  const handlePreview = async () => {
    setBusy(true);
    setActionError(null);
    setApplyResult(null);
    try {
      setPreview(await api.studioPreviewSpec(activeYaml));
    } catch (err) {
      setActionError(err instanceof Error ? err.message : "Preview failed");
    } finally {
      setBusy(false);
    }
  };

  const handleApply = async () => {
    setBusy(true);
    setActionError(null);
    try {
      const res = await api.studioApplySpec(activeYaml, true);
      setApplyResult(res);
      await loadStudio();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : "Apply failed");
    } finally {
      setBusy(false);
    }
  };

  const handleSelfHeal = async (action: string, targetId?: string) => {
    setBusy(true);
    setActionError(null);
    try {
      setHealResult(await api.studioSelfHeal(action, targetId));
      await loadStudio();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : "Self-heal action failed");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Badge variant={studioOnline ? "success" : "secondary"}>
            {studioOnline === null
              ? "Connecting to Control Plane..."
              : studioOnline
                ? "Control Plane Connected"
                : "Offline Mode (Local Builder Active)"}
          </Badge>
          {studioStatus && (
            <Badge variant={studioStatus.allow_write ? "warning" : "outline"}>
              {studioStatus.allow_write ? "Write Enabled" : "Read-Only Preview"}
            </Badge>
          )}
        </div>
        <Button size="sm" variant="outline" onClick={() => void loadStudio()} disabled={refreshing}>
          <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
          Refresh Studio
        </Button>
      </div>

      {studioOnline === false && (
        <Alert>
          <AlertTitle>Control Plane Offline</AlertTitle>
          <AlertDescription>
            Start the opt-in localhost-only sidecar with <code>make up-studio</code> to enable live
            Blueprint Preview, Time Machine, Self-Heal actions, and Integrations status. It is
            automatically excluded from production.
          </AlertDescription>
        </Alert>
      )}

      {actionError && (
        <Alert variant="destructive">
          <AlertTitle>Studio Action Error</AlertTitle>
          <AlertDescription>{actionError}</AlertDescription>
        </Alert>
      )}

      {/* 1. Plain-English Health & Self-Heal Center */}
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <HeartPulse className="h-5 w-5" />
            Plain-English Health &amp; Self-Heal Center
          </CardTitle>
          <CardDescription>
            {studioStatus?.plain_summary ??
              "Human-readable status of your personal stack — works even in lean mode without Grafana."}
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          {degraded.length === 0 && (incidents?.incidents.length ?? 0) === 0 ? (
            <Alert variant="success">
              <AlertTitle className="flex items-center gap-2">
                <CheckCircle2 className="h-4 w-4" />
                All Core Systems Healthy
              </AlertTitle>
              <AlertDescription>
                {incidents?.summary ??
                  "Database, cache, message queue, and secret vault are responding normally."}
              </AlertDescription>
            </Alert>
          ) : (
            <div className="space-y-2">
              {incidents?.incidents.map((inc, idx) => (
                <Alert
                  key={`${inc.component}-${idx}`}
                  variant={inc.severity === "critical" ? "destructive" : "default"}
                >
                  <AlertTitle className="flex items-center gap-2">
                    <ShieldAlert className="h-4 w-4" />
                    {inc.title}
                  </AlertTitle>
                  <AlertDescription>{inc.plain_explanation}</AlertDescription>
                </Alert>
              ))}
              {!incidents && degraded.length > 0 && (
                <Alert variant="destructive">
                  <AlertTitle className="flex items-center gap-2">
                    <ShieldAlert className="h-4 w-4" />
                    {degraded.length} Component(s) Need Attention
                  </AlertTitle>
                  <AlertDescription>
                    Issues detected in:{" "}
                    {degraded.map((d) => `${d.name} (${d.detail ?? "unreachable"})`).join(", ")}.
                  </AlertDescription>
                </Alert>
              )}
            </div>
          )}

          {studioOnline && (
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() => void handleSelfHeal("recover_stale_jobs")}
              >
                <Wrench className="h-3.5 w-3.5" /> Recover Stale Jobs
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() => void handleSelfHeal("test_notification")}
              >
                <Bell className="h-3.5 w-3.5" /> Send Test Notification
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() => void handleSelfHeal("test_llm")}
              >
                <Sparkles className="h-3.5 w-3.5" /> Check LLM Config
              </Button>
            </div>
          )}

          {healResult && (
            <Alert variant={healResult.ok ? "success" : "destructive"}>
              <AlertTitle>{healResult.action}</AlertTitle>
              <AlertDescription>{healResult.message}</AlertDescription>
            </Alert>
          )}
        </CardContent>
      </Card>

      {/* 2. Blueprint Gallery */}
      {blueprints.length > 0 && (
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <Layers className="h-5 w-5" />
              Blueprint Gallery
            </CardTitle>
            <CardDescription>
              Click any starter blueprint to load its full-stack YAML specification into the wizard.
            </CardDescription>
          </CardHeader>
          <CardContent className="grid gap-3 md:grid-cols-2">
            {blueprints.map((bp) => (
              <button
                key={bp.slug}
                type="button"
                onClick={() => {
                  setSpecYaml(bp.yaml);
                  setPreview(null);
                  setApplyResult(null);
                }}
                className="rounded-lg border p-4 text-left transition-colors hover:bg-muted/60"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="font-semibold">{bp.title}</span>
                  <span className="font-mono text-xs text-muted-foreground">{bp.entity}</span>
                </div>
                <p className="mt-1 text-xs text-muted-foreground">{bp.description}</p>
                <div className="mt-3 flex flex-wrap gap-1.5">
                  <Badge variant="secondary">{bp.field_count} fields</Badge>
                  {bp.has_workflow && <Badge variant="outline">workflow</Badge>}
                  {bp.has_jobs && <Badge variant="outline">jobs</Badge>}
                  {bp.searchable && <Badge variant="outline">search</Badge>}
                  {bp.embeddable && <Badge variant="outline">pgvector</Badge>}
                </div>
              </button>
            ))}
          </CardContent>
        </Card>
      )}

      {/* 3. Spec Wizard & Live Preview / Apply */}
      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <CardTitle className="flex items-center gap-2">
                <Wand2 className="h-5 w-5" />
                Spec Wizard &amp; Live Blueprint Preview
              </CardTitle>
              <CardDescription>
                Generate a <code>FeatureSpec</code> YAML, validate &amp; preview every file before
                writing, or copy the deterministic CLI commands.
              </CardDescription>
            </div>
            <Badge variant="secondary">Deterministic Compiler</Badge>
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          {studioOnline && (
            <div className="space-y-2 rounded-lg border bg-muted/40 p-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <Label htmlFor="studio-draft-prompt" className="flex items-center gap-1.5 font-medium">
                  <Sparkles className="h-3.5 w-3.5" />
                  Plain-English AI Spec Drafter
                </Label>
                {draftMeta && (
                  <Badge variant={draftMeta.used_fallback ? "warning" : "success"}>
                    {draftMeta.provider} ({draftMeta.model})
                    {draftMeta.used_fallback ? " · fallback" : ""}
                  </Badge>
                )}
              </div>
              <div className="flex flex-col gap-2 sm:flex-row">
                <Input
                  id="studio-draft-prompt"
                  value={draftPrompt}
                  onChange={(e) => setDraftPrompt(e.target.value)}
                  placeholder="e.g. Track recurring subscriptions with amount cents, renewal date, active flag, and nightly reminder"
                />
                <Button
                  size="sm"
                  onClick={() => void handleDraftSpec()}
                  disabled={busy || !draftPrompt.trim()}
                >
                  <Sparkles className="h-3.5 w-3.5" /> Draft Spec
                </Button>
              </div>
              {draftMeta && draftMeta.warnings.length > 0 && (
                <p className="text-xs text-muted-foreground">{draftMeta.warnings.join(" ")}</p>
              )}
            </div>
          )}

          <div className="grid gap-4 md:grid-cols-2">
            <div className="space-y-1.5">
              <Label htmlFor="studio-entity">Entity name (singular)</Label>
              <Input
                id="studio-entity"
                value={featureName}
                onChange={(e) => setFeatureName(e.target.value)}
                placeholder="expense"
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="studio-fields">Fields (name:type)</Label>
              <Input
                id="studio-fields"
                value={fields}
                onChange={(e) => setFields(e.target.value)}
                placeholder="title:string,amount_cents:i64"
              />
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-6">
            <div className="flex items-center gap-2">
              <Switch id="studio-job" checked={includeJob} onCheckedChange={setIncludeJob} />
              <Label htmlFor="studio-job">Include nightly job</Label>
            </div>
            <div className="flex items-center gap-2">
              <Switch id="studio-search" checked={includeSearch} onCheckedChange={setIncludeSearch} />
              <Label htmlFor="studio-search">Full-text search (tsvector)</Label>
            </div>
            <Button
              size="sm"
              variant="outline"
              onClick={() => {
                setSpecYaml(generatedYaml);
                setPreview(null);
              }}
            >
              Load Form into YAML
            </Button>
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="studio-yaml">FeatureSpec YAML</Label>
            <Textarea
              id="studio-yaml"
              value={activeYaml}
              onChange={(e) => setSpecYaml(e.target.value)}
              className="min-h-56 font-mono text-xs"
            />
          </div>

          <div className="flex flex-wrap gap-2">
            {studioOnline && (
              <>
                <Button size="sm" onClick={() => void handlePreview()} disabled={busy}>
                  <FileCode2 className="h-3.5 w-3.5" /> Validate &amp; Preview Files
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={busy || !studioStatus?.allow_write}
                  title={
                    studioStatus?.allow_write
                      ? "Compile spec into mounted workspace"
                      : "Set FACTORY_ALLOW_WRITE=true in .env to enable workspace writes"
                  }
                  onClick={() => void handleApply()}
                >
                  <Play className="h-3.5 w-3.5" /> Apply to Workspace
                </Button>
              </>
            )}
            <Button size="sm" variant="outline" onClick={() => void handleCopyCli()}>
              <Copy className="h-3.5 w-3.5" /> {copied ? "Copied CLI!" : "Copy CLI Commands"}
            </Button>
          </div>

          {preview && (
            <Alert variant={preview.valid ? "success" : "destructive"}>
              <AlertTitle>
                {preview.valid
                  ? `Valid spec for '${preview.entity ?? ""}' (${preview.planned_files.length} planned actions)`
                  : "Spec validation failed"}
              </AlertTitle>
              <AlertDescription>
                {preview.errors.length > 0 && (
                  <ul className="list-disc pl-4">
                    {preview.errors.map((e, i) => (
                      <li key={i}>{e}</li>
                    ))}
                  </ul>
                )}
                {preview.planned_files.length > 0 && (
                  <pre className="mt-2 max-h-48 overflow-auto rounded border bg-muted p-2 font-mono text-xs">
                    {preview.planned_files.join("\n")}
                  </pre>
                )}
              </AlertDescription>
            </Alert>
          )}

          {applyResult && (
            <Alert variant="success">
              <AlertTitle>Compiled &apos;{applyResult.entity}&apos; into workspace</AlertTitle>
              <AlertDescription>
                Wrote {applyResult.written_files.length} file action(s). Next steps:{" "}
                <code>{applyResult.next_steps.join(" && ")}</code>
              </AlertDescription>
            </Alert>
          )}
        </CardContent>
      </Card>

      {/* 4. Time Machine & 5. Vault/Integrations */}
      {studioOnline && (
        <div className="grid gap-6 md:grid-cols-2">
          <Card>
            <CardHeader>
              <CardTitle className="flex items-center gap-2">
                <GitBranch className="h-5 w-5" />
                Time Machine
              </CardTitle>
              <CardDescription>
                Reversible Git snapshots, encrypted backup archives, and open worktree transactions.
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-4 text-xs">
              <div>
                <p className="mb-1 font-medium">
                  Snapshot Tags ({timeMachine?.snapshot_tags.length ?? 0})
                </p>
                {(timeMachine?.snapshot_tags ?? []).length === 0 ? (
                  <p className="text-muted-foreground">
                    None yet — run <code>make snapshot</code> to create one.
                  </p>
                ) : (
                  <div className="space-y-1">
                    {timeMachine?.snapshot_tags.slice(0, 6).map((t) => (
                      <div
                        key={t.tag}
                        className="flex items-center justify-between rounded border px-2 py-1 font-mono"
                      >
                        <span>{t.tag}</span>
                        <span className="text-muted-foreground">{t.commit}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <div>
                <p className="mb-1 font-medium">
                  Backup Archives ({timeMachine?.backups.length ?? 0})
                </p>
                {(timeMachine?.backups ?? []).length === 0 ? (
                  <p className="text-muted-foreground">
                    None yet — run <code>make backup</code> or <code>make restore-drill</code>.
                  </p>
                ) : (
                  <div className="space-y-1">
                    {timeMachine?.backups.slice(0, 5).map((b) => (
                      <div
                        key={b.filename}
                        className="flex items-center justify-between gap-2 rounded border px-2 py-1"
                      >
                        <span className="truncate font-mono">{b.filename}</span>
                        <div className="flex shrink-0 gap-1">
                          <Badge variant="outline">{formatBytes(b.size_bytes)}</Badge>
                          {b.encrypted && <Badge variant="success">enc</Badge>}
                          {b.has_checksum && <Badge variant="secondary">sha256</Badge>}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <div>
                <p className="mb-1 font-medium">
                  Worktree Transactions ({timeMachine?.transactions.length ?? 0})
                </p>
                {(timeMachine?.transactions ?? []).length === 0 ? (
                  <p className="text-muted-foreground">No active agent transactions.</p>
                ) : (
                  <div className="space-y-1">
                    {timeMachine?.transactions.map((tx) => (
                      <div
                        key={tx.name}
                        className="flex items-center justify-between rounded border px-2 py-1 font-mono"
                      >
                        <span>{tx.name}</span>
                        <Badge variant="outline">{tx.branch}</Badge>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle className="flex items-center gap-2">
                <ShieldCheck className="h-5 w-5" />
                Vault &amp; Integrations
              </CardTitle>
              <CardDescription>
                Redacted runtime configuration overview — secret values are never exposed.
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-3 text-xs">
              {integrations && (
                <>
                  <div className="flex items-center justify-between rounded border px-3 py-2">
                    <div>
                      <p className="font-medium">OpenBao Secret Vault</p>
                      <p className="font-mono text-muted-foreground">{integrations.openbao_addr}</p>
                    </div>
                    <Badge variant={integrations.openbao_healthy ? "success" : "destructive"}>
                      {integrations.openbao_healthy ? "healthy" : "down"}
                    </Badge>
                  </div>
                  <div className="flex items-center justify-between rounded border px-3 py-2">
                    <div>
                      <p className="font-medium">LLM Port ({integrations.llm_provider})</p>
                      <p className="font-mono text-muted-foreground">{integrations.llm_model}</p>
                    </div>
                    <Badge variant={integrations.llm_api_key_configured ? "success" : "secondary"}>
                      {integrations.llm_api_key_configured ? "key set" : "local/no key"}
                    </Badge>
                  </div>
                  <div className="flex items-center justify-between rounded border px-3 py-2">
                    <div>
                      <p className="font-medium">Owner Notifications</p>
                      <p className="text-muted-foreground">ntfy push / HMAC webhook</p>
                    </div>
                    <Badge
                      variant={
                        integrations.notify_ntfy_configured || integrations.notify_webhook_configured
                          ? "success"
                          : "secondary"
                      }
                    >
                      {integrations.notify_ntfy_configured
                        ? "ntfy"
                        : integrations.notify_webhook_configured
                          ? "webhook"
                          : "log fallback"}
                    </Badge>
                  </div>
                  <div className="flex items-center justify-between rounded border px-3 py-2">
                    <div className="flex items-center gap-2">
                      <Database className="h-4 w-4 text-muted-foreground" />
                      <div>
                        <p className="font-medium">Local Blob Storage</p>
                        <p className="font-mono text-muted-foreground">
                          {integrations.storage_local_dir}
                        </p>
                      </div>
                    </div>
                    <Badge variant="outline">volume</Badge>
                  </div>
                </>
              )}
            </CardContent>
          </Card>
        </div>
      )}
    </div>
  );
}
