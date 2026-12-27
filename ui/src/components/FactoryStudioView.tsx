import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Bell,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Copy,
  Database,
  FileCode2,
  GitBranch,
  HeartPulse,
  Layers,
  Play,
  Plus,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Stethoscope,
  Trash2,
  Wand2,
  Wrench,
} from "lucide-react";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input, Textarea } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Select } from "@/components/ui/select";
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
  type StudioDoctorDto,
  type StudioStatus,
  type TimeMachineDto,
} from "@/lib/api";
import { formatBytes } from "@/lib/encoding";

const FIELD_TYPES = [
  "string",
  "text",
  "i64",
  "f64",
  "bool",
  "uuid",
  "date",
  "timestamp",
  "json",
  "enum",
] as const;

type FieldTypeOption = (typeof FIELD_TYPES)[number];

interface BuilderField {
  id: string;
  name: string;
  type: FieldTypeOption;
  nullable: boolean;
  indexed: boolean;
  unique: boolean;
  enumValues: string;
}

function makeField(
  name: string,
  type: FieldTypeOption,
  overrides: Partial<BuilderField> = {},
): BuilderField {
  return {
    id: `${name}-${Math.random().toString(36).slice(2, 8)}`,
    name,
    type,
    nullable: false,
    indexed: false,
    unique: false,
    enumValues: "",
    ...overrides,
  };
}

/**
 * Interactive Zero-CLI **Factory Studio** workbench backed by `factory-control`
 * (`--profile studio`, disabled in production). Gracefully falls back offline when stopped.
 */
export function FactoryStudioView({ health }: { health: HealthStatus | null }) {
  const [featureName, setFeatureName] = useState("expense");
  const [builderFields, setBuilderFields] = useState<BuilderField[]>([
    makeField("title", "string", { indexed: true }),
    makeField("amount_cents", "i64"),
    makeField("category", "string"),
  ]);
  const [includeJob, setIncludeJob] = useState(true);
  const [includeSearch, setIncludeSearch] = useState(true);
  const [includeWorkflow, setIncludeWorkflow] = useState(false);
  const [showRawYaml, setShowRawYaml] = useState(false);
  const [copied, setCopied] = useState(false);

  // Live control plane state
  const [studioOnline, setStudioOnline] = useState<boolean | null>(null);
  const [studioStatus, setStudioStatus] = useState<StudioStatus | null>(null);
  const [doctor, setDoctor] = useState<StudioDoctorDto | null>(null);
  const [blueprints, setBlueprints] = useState<BlueprintDto[]>([]);
  const [timeMachine, setTimeMachine] = useState<TimeMachineDto | null>(null);
  const [incidents, setIncidents] = useState<IncidentsResponse | null>(null);
  const [integrations, setIntegrations] = useState<IntegrationsDto | null>(null);
  const [refreshing, setRefreshing] = useState(false);

  // Spec editor & compiler preview/apply state
  const [specYaml, setSpecYaml] = useState("");
  const [yamlSource, setYamlSource] = useState<"builder" | "custom">("builder");
  const [draftPrompt, setDraftPrompt] = useState("");
  const [draftMeta, setDraftMeta] = useState<SpecDraftResponse | null>(null);
  const [preview, setPreview] = useState<SpecPreviewResponse | null>(null);
  const [previewedYaml, setPreviewedYaml] = useState<string | null>(null);
  const [confirmApplyOpen, setConfirmApplyOpen] = useState(false);
  const [confirmUncompileOpen, setConfirmUncompileOpen] = useState(false);
  const [onboardingDismissed, setOnboardingDismissed] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("factory-studio-onboarding-dismissed") === "1";
    } catch {
      return false;
    }
  });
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
    const fieldLines = builderFields
      .map((f) => {
        const cleanName =
          f.name
            .trim()
            .toLowerCase()
            .replace(/[^a-z0-9_]+/g, "_") || "field";
        const lines = [`  - name: ${cleanName}`, `    type: ${f.type}`];
        if (f.nullable) lines.push("    nullable: true");
        if (f.indexed) lines.push("    indexed: true");
        if (f.unique) lines.push("    unique: true");
        if (f.type === "enum") {
          const vals = f.enumValues
            .split(",")
            .map((v) => v.trim().toLowerCase().replace(/[^a-z0-9_]+/g, "_"))
            .filter(Boolean);
          lines.push(`    values: [${(vals.length > 0 ? vals : ["open", "closed"]).join(", ")}]`);
        }
        return lines.join("\n");
      })
      .join("\n");

    const workflowBlock = includeWorkflow
      ? [
          "workflow:",
          "  initial: draft",
          "  states: [draft, active, archived]",
          "  transitions:",
          "    - from: draft",
          "      to: active",
          "      action: activate",
          "    - from: active",
          "      to: archived",
          "      action: archive",
        ]
      : [];

    const jobBlock = includeJob
      ? [
          "jobs:",
          `  - name: nightly_${safeSlug}_summary`,
          "    schedule: cron",
          '    cron_expr: "0 0 8 * * *"',
          `    description: Nightly summary for ${safeSlug}.`,
        ]
      : [];

    return [
      "---",
      "version: 1",
      `entity: ${safeSlug}`,
      `description: Personal ${safeSlug} tracker.`,
      "fields:",
      fieldLines || "  - name: title\n    type: string",
      `searchable: ${includeSearch}`,
      "embeddable: false",
      ...workflowBlock,
      "api:",
      "  enabled: true",
      "  cached: true",
      "  publish_events: true",
      "  routes: [list, get, create, update, delete]",
      ...jobBlock,
      "ui:",
      "  enabled: true",
      `  title: ${safeSlug.charAt(0).toUpperCase()}${safeSlug.slice(1)}s`,
    ].join("\n");
  }, [safeSlug, builderFields, includeJob, includeSearch, includeWorkflow]);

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

      const [docRes, bpRes, tmRes, incRes, intRes] = await Promise.allSettled([
        api.studioDoctor(),
        api.studioBlueprints(),
        api.studioTimeMachine(),
        api.studioIncidents(),
        api.studioIntegrations(),
      ]);
      if (docRes.status === "fulfilled") setDoctor(docRes.value);
      if (bpRes.status === "fulfilled") {
        setBlueprints(bpRes.value);
      }
      if (tmRes.status === "fulfilled") setTimeMachine(tmRes.value);
      if (incRes.status === "fulfilled") setIncidents(incRes.value);
      if (intRes.status === "fulfilled") setIntegrations(intRes.value);
    } catch {
      setStudioOnline(false);
      setStudioStatus(null);
      setDoctor(null);
    } finally {
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void loadStudio();
  }, [loadStudio]);

  const activeYaml = yamlSource === "custom" ? specYaml : generatedYaml;
  const degraded = (health?.checks ?? []).filter((c) => !c.ok);

  useEffect(() => {
    if (previewedYaml !== null && previewedYaml !== activeYaml) {
      setPreview(null);
      setPreviewedYaml(null);
    }
  }, [activeYaml, previewedYaml]);

  const updateField = (id: string, patch: Partial<BuilderField>) => {
    setYamlSource("builder");
    setBuilderFields((prev) => prev.map((f) => (f.id === id ? { ...f, ...patch } : f)));
  };

  const addField = () => {
    setYamlSource("builder");
    setBuilderFields((prev) => [...prev, makeField(`field_${prev.length + 1}`, "string")]);
  };

  const removeField = (id: string) => {
    setYamlSource("builder");
    setBuilderFields((prev) => (prev.length > 1 ? prev.filter((f) => f.id !== id) : prev));
  };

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
      setYamlSource("custom");
      setShowRawYaml(true);
    } catch (err) {
      setActionError(err instanceof Error ? err.message : "Draft spec failed");
    } finally {
      setBusy(false);
    }
  };

  const handlePreview = async (yamlOverride?: string): Promise<SpecPreviewResponse | null> => {
    const targetYaml = yamlOverride ?? activeYaml;
    setBusy(true);
    setActionError(null);
    setApplyResult(null);
    try {
      const nextPreview = await api.studioPreviewSpec(targetYaml);
      setPreview(nextPreview);
      setPreviewedYaml(targetYaml);
      return nextPreview;
    } catch (err) {
      setPreview(null);
      setPreviewedYaml(null);
      setActionError(err instanceof Error ? err.message : "Preview failed");
      return null;
    } finally {
      setBusy(false);
    }
  };

  const handleRequestApply = async () => {
    const isFreshValid = preview?.valid === true && previewedYaml === activeYaml;
    if (isFreshValid) {
      setConfirmApplyOpen(true);
      return;
    }
    const freshPreview = await handlePreview(activeYaml);
    if (freshPreview?.valid === true) {
      setConfirmApplyOpen(true);
    }
  };

  const handleApply = async () => {
    setConfirmApplyOpen(false);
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

  const handleUncompile = async () => {
    setConfirmUncompileOpen(false);
    setBusy(true);
    setActionError(null);
    setApplyResult(null);
    try {
      const res = await api.studioUncompileSpec(activeYaml);
      setApplyResult(res);
      await loadStudio();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : "Uncompile failed");
    } finally {
      setBusy(false);
    }
  };

  const dismissOnboarding = () => {
    setOnboardingDismissed(true);
    try {
      window.localStorage.setItem("factory-studio-onboarding-dismissed", "1");
    } catch {
      // Ignore storage errors in restricted contexts.
    }
  };

  const handleSelfHeal = async (action: string, targetId?: string | null) => {
    setBusy(true);
    setActionError(null);
    try {
      setHealResult(await api.studioSelfHeal(action, targetId ?? undefined));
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
        <Button
          size="sm"
          variant="outline"
          aria-label="Refresh Studio"
          onClick={() => void loadStudio()}
          disabled={refreshing}
        >
          <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
          Refresh Studio
        </Button>
      </div>

      {studioOnline === false && (
        <Alert>
          <AlertTitle>Control Plane Offline</AlertTitle>
          <AlertDescription>
            Start the opt-in localhost-only sidecar with <code>make up-studio</code> to enable live
            Doctor checks, Blueprint Preview, Time Machine, Self-Heal actions, and Integrations
            status. It is automatically excluded from production.
          </AlertDescription>
        </Alert>
      )}

      {actionError && (
        <Alert variant="destructive">
          <AlertTitle>Studio Action Error</AlertTitle>
          <AlertDescription>{actionError}</AlertDescription>
        </Alert>
      )}

      {/* 0. Guided Solo Onboarding Checklist (dismissible) */}
      {!onboardingDismissed && studioOnline && (
        <Card>
          <CardHeader>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <CardTitle className="flex items-center gap-2">
                  <Sparkles className="h-5 w-5" />
                  Guided Solo Onboarding Checklist
                </CardTitle>
                <CardDescription>
                  Four quick steps to verify your personal Software Factory before building.
                </CardDescription>
              </div>
              <Button size="sm" variant="ghost" onClick={dismissOnboarding}>
                Dismiss
              </Button>
            </div>
          </CardHeader>
          <CardContent className="grid gap-2 md:grid-cols-2 text-xs">
            {[
              {
                label: "Connect Factory Control Plane",
                done: studioOnline === true,
                hint: "Run `make up-studio` when offline.",
              },
              {
                label: "Sync Environment (.env)",
                done: doctor?.checks.find((c) => c.id === "env_sync")?.status === "ok",
                hint: "Run `cargo factory env-sync` safely.",
              },
              {
                label: "Verify Core Services Healthy",
                done: (doctor?.error_count ?? 0) === 0,
                hint: "Inspect failing service badges below.",
              },
              {
                label: "Create a Safety Snapshot or Backup",
                done:
                  (timeMachine?.snapshot_tags.length ?? 0) > 0 ||
                  (timeMachine?.backups.length ?? 0) > 0,
                hint: "Click Create Snapshot in Time Machine below.",
              },
            ].map((step) => (
              <div
                key={step.label}
                className="flex items-start justify-between gap-2 rounded-lg border px-3 py-2"
              >
                <div>
                  <p className="font-medium">{step.label}</p>
                  {!step.done && <p className="text-muted-foreground">{step.hint}</p>}
                </div>
                {step.done ? (
                  <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-500" />
                ) : (
                  <AlertTriangle className="h-4 w-4 shrink-0 text-amber-500" />
                )}
              </div>
            ))}
          </CardContent>
        </Card>
      )}

      {/* 1. Plain-English Doctor & Onboarding Checklist */}
      {doctor && (
        <Card>
          <CardHeader>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <CardTitle className="flex items-center gap-2">
                  <Stethoscope className="h-5 w-5" />
                  Plain-English Doctor Checklist
                </CardTitle>
                <CardDescription>
                  Automated readiness checks across config sync, services, contracts, and backups.
                </CardDescription>
              </div>
              <Badge
                variant={
                  doctor.error_count > 0
                    ? "destructive"
                    : doctor.warning_count > 0
                      ? "warning"
                      : "success"
                }
              >
                {doctor.error_count > 0
                  ? `${doctor.error_count} error(s)`
                  : doctor.warning_count > 0
                    ? `${doctor.warning_count} tip(s)`
                    : "All Green"}
              </Badge>
            </div>
          </CardHeader>
          <CardContent className="grid gap-2 md:grid-cols-2">
            {doctor.checks.map((chk) => (
              <div
                key={chk.id}
                className="flex items-start justify-between gap-3 rounded-lg border px-3 py-2 text-xs"
              >
                <div className="space-y-0.5">
                  <p className="font-medium">{chk.label}</p>
                  <p className="text-muted-foreground">{chk.detail}</p>
                  {chk.action_hint && (
                    <p className="font-mono text-[11px] text-primary">{chk.action_hint}</p>
                  )}
                </div>
                {chk.status === "ok" ? (
                  <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-500" />
                ) : chk.status === "warn" ? (
                  <AlertTriangle className="h-4 w-4 shrink-0 text-amber-500" />
                ) : (
                  <ShieldAlert className="h-4 w-4 shrink-0 text-destructive" />
                )}
              </div>
            ))}
          </CardContent>
        </Card>
      )}

      {/* 2. Plain-English Health & One-Click Self-Heal Center */}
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
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div>
                      <AlertTitle className="flex items-center gap-2">
                        <ShieldAlert className="h-4 w-4" />
                        {inc.title}
                      </AlertTitle>
                      <AlertDescription>{inc.plain_explanation}</AlertDescription>
                    </div>
                    {studioOnline && inc.suggested_action && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() =>
                          void handleSelfHeal(inc.suggested_action ?? "", inc.target_id)
                        }
                      >
                        <Wrench className="h-3.5 w-3.5" />
                        {inc.suggested_action === "retry_job" ? "Retry Job" : "Fix Now"}
                      </Button>
                    )}
                  </div>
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

      {/* 3. Blueprint Gallery */}
      {blueprints.length > 0 && (
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <Layers className="h-5 w-5" />
              Blueprint Gallery
            </CardTitle>
            <CardDescription>
              Click any starter blueprint to load its full-stack specification into the previewer.
            </CardDescription>
          </CardHeader>
          <CardContent className="grid gap-3 md:grid-cols-2">
            {blueprints.map((bp) => (
              <button
                key={bp.slug}
                type="button"
                onClick={() => {
                  setSpecYaml(bp.yaml);
                  setYamlSource("custom");
                  setShowRawYaml(true);
                  setPreview(null);
                  setPreviewedYaml(null);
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

      {/* 4. Zero-CLI Visual Feature Builder & Live Preview / Apply */}
      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <CardTitle className="flex items-center gap-2">
                <Wand2 className="h-5 w-5" />
                Visual Feature Builder &amp; Live Preview
              </CardTitle>
              <CardDescription>
                Design a new entity visually (no YAML required), preview every generated file, and
                confirm before writing to disk.
              </CardDescription>
            </div>
            <Badge variant="secondary">Zero-CLI Compiler</Badge>
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          {studioOnline && (
            <div className="space-y-2 rounded-lg border bg-muted/40 p-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <Label
                  htmlFor="studio-draft-prompt"
                  className="flex items-center gap-1.5 font-medium"
                >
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
              <Label htmlFor="studio-entity">Entity Name (singular snake_case)</Label>
              <Input
                id="studio-entity"
                value={featureName}
                onChange={(e) => {
                  setYamlSource("builder");
                  setFeatureName(e.target.value);
                }}
                placeholder="expense"
              />
            </div>
            <div className="flex flex-wrap items-end gap-4">
              <div className="flex items-center gap-2">
                <Switch
                  id="studio-job"
                  checked={includeJob}
                  onCheckedChange={(v) => {
                    setYamlSource("builder");
                    setIncludeJob(v);
                  }}
                />
                <Label htmlFor="studio-job">Nightly job</Label>
              </div>
              <div className="flex items-center gap-2">
                <Switch
                  id="studio-search"
                  checked={includeSearch}
                  onCheckedChange={(v) => {
                    setYamlSource("builder");
                    setIncludeSearch(v);
                  }}
                />
                <Label htmlFor="studio-search">Full-text search</Label>
              </div>
              <div className="flex items-center gap-2">
                <Switch
                  id="studio-wf"
                  checked={includeWorkflow}
                  onCheckedChange={(v) => {
                    setYamlSource("builder");
                    setIncludeWorkflow(v);
                  }}
                />
                <Label htmlFor="studio-wf">Workflow states</Label>
              </div>
            </div>
          </div>

          <div className="space-y-2 rounded-lg border p-3">
            <div className="flex items-center justify-between">
              <Label className="font-medium">Visual Field Builder</Label>
              <Button size="sm" variant="outline" onClick={addField}>
                <Plus className="h-3.5 w-3.5" /> Add Field
              </Button>
            </div>
            <div className="space-y-2">
              {builderFields.map((field) => (
                <div
                  key={field.id}
                  className="grid gap-2 rounded border bg-muted/20 p-2 md:grid-cols-12 md:items-center"
                >
                  <div className="md:col-span-3">
                    <Input
                      aria-label="Field name"
                      value={field.name}
                      onChange={(e) => updateField(field.id, { name: e.target.value })}
                      placeholder="field_name"
                    />
                  </div>
                  <div className="md:col-span-2">
                    <Select
                      aria-label={`Field type for ${field.name}`}
                      value={field.type}
                      onChange={(e) =>
                        updateField(field.id, { type: e.target.value as FieldTypeOption })
                      }
                    >
                      {FIELD_TYPES.map((t) => (
                        <option key={t} value={t}>
                          {t}
                        </option>
                      ))}
                    </Select>
                  </div>
                  <div className="flex flex-wrap items-center gap-3 text-xs md:col-span-4">
                    <label className="inline-flex items-center gap-1">
                      <input
                        type="checkbox"
                        checked={field.nullable}
                        onChange={(e) => updateField(field.id, { nullable: e.target.checked })}
                      />
                      nullable
                    </label>
                    <label className="inline-flex items-center gap-1">
                      <input
                        type="checkbox"
                        checked={field.indexed}
                        onChange={(e) => updateField(field.id, { indexed: e.target.checked })}
                      />
                      indexed
                    </label>
                    <label className="inline-flex items-center gap-1">
                      <input
                        type="checkbox"
                        checked={field.unique}
                        onChange={(e) => updateField(field.id, { unique: e.target.checked })}
                      />
                      unique
                    </label>
                  </div>
                  <div className="flex items-center justify-end gap-2 md:col-span-3">
                    {field.type === "enum" && (
                      <Input
                        aria-label={`Enum values for ${field.name}`}
                        value={field.enumValues}
                        onChange={(e) => updateField(field.id, { enumValues: e.target.value })}
                        placeholder="open,closed"
                      />
                    )}
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={builderFields.length <= 1}
                      aria-label={`Remove field ${field.name}`}
                      onClick={() => removeField(field.id)}
                    >
                      <Trash2 className="h-4 w-4 text-destructive" />
                    </Button>
                  </div>
                </div>
              ))}
            </div>
            <div className="flex flex-wrap gap-2 pt-1">
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  setSpecYaml(generatedYaml);
                  setYamlSource("builder");
                  setPreview(null);
                  setPreviewedYaml(null);
                  if (studioOnline) {
                    void handlePreview(generatedYaml);
                  }
                }}
              >
                Sync Visual Builder → Spec
              </Button>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => setShowRawYaml((s) => !s)}
              >
                {showRawYaml ? (
                  <ChevronUp className="h-3.5 w-3.5" />
                ) : (
                  <ChevronDown className="h-3.5 w-3.5" />
                )}
                {showRawYaml ? "Hide Advanced YAML" : "Show Advanced YAML"}
              </Button>
            </div>
          </div>

          {showRawYaml && (
            <div className="space-y-1.5">
              <Label htmlFor="studio-yaml">Advanced FeatureSpec YAML</Label>
              <Textarea
                id="studio-yaml"
                value={activeYaml}
                onChange={(e) => {
                  setSpecYaml(e.target.value);
                  setYamlSource("custom");
                }}
                className="min-h-56 font-mono text-xs"
              />
            </div>
          )}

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
                      ? "Preview and confirm before writing generated files"
                      : "Set FACTORY_ALLOW_WRITE=true in .env to enable workspace writes"
                  }
                  onClick={() => void handleRequestApply()}
                >
                  <Play className="h-3.5 w-3.5" /> Apply to Workspace
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy || !studioStatus?.allow_write}
                  title={
                    studioStatus?.allow_write
                      ? "Remove generated files and anchored blocks for this spec"
                      : "Set FACTORY_ALLOW_WRITE=true in .env to enable workspace writes"
                  }
                  onClick={() => setConfirmUncompileOpen(true)}
                >
                  <Trash2 className="h-3.5 w-3.5" /> Uncompile Spec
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
                  ? `Valid spec for '${preview.entity ?? ""}' (${preview.file_previews.length} planned action(s))`
                  : "Spec validation failed"}
              </AlertTitle>
              <AlertDescription className="space-y-2">
                {preview.errors.length > 0 && (
                  <ul className="list-disc pl-4">
                    {preview.errors.map((e, i) => (
                      <li key={i}>{e}</li>
                    ))}
                  </ul>
                )}
                {preview.file_previews.length > 0 && (
                  <div className="space-y-1.5 pt-1">
                    {preview.file_previews.map((fp, idx) => (
                      <div
                        key={`${fp.path}-${idx}`}
                        className="rounded border bg-background/80 px-2.5 py-1.5 text-xs"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex items-center gap-2">
                            <Badge variant={fp.action === "write" ? "default" : "outline"}>
                              {fp.action === "write" ? "CREATE" : "PATCH"}
                            </Badge>
                            <span className="font-mono">{fp.path}</span>
                          </div>
                          <span className="text-muted-foreground">{fp.summary}</span>
                        </div>
                        {fp.content_preview && (
                          <details className="mt-1.5">
                            <summary className="cursor-pointer text-[11px] text-primary">
                              Inspect existing file preview
                            </summary>
                            <pre className="mt-1 max-h-48 overflow-auto rounded bg-muted p-2 font-mono text-[11px]">
                              <code>{fp.content_preview}</code>
                            </pre>
                          </details>
                        )}
                      </div>
                    ))}
                  </div>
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

      {/* 5. Time Machine & 6. Vault/Integrations */}
      {studioOnline && (
        <div className="grid gap-6 md:grid-cols-2">
          <Card>
            <CardHeader>
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                  <CardTitle className="flex items-center gap-2">
                    <GitBranch className="h-5 w-5" />
                    Time Machine
                  </CardTitle>
                  <CardDescription>
                    Reversible Git snapshots, encrypted backup archives, and open worktree transactions.
                  </CardDescription>
                </div>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy || !studioStatus?.allow_write}
                  title={
                    studioStatus?.allow_write
                      ? "Create a lightweight factory-snap-* Git tag"
                      : "Set FACTORY_ALLOW_WRITE=true in .env to create snapshots"
                  }
                  onClick={() => void handleSelfHeal("create_snapshot")}
                >
                  <GitBranch className="h-3.5 w-3.5" /> Create Snapshot
                </Button>
              </div>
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

      <Dialog open={confirmApplyOpen} onOpenChange={setConfirmApplyOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Confirm Workspace Generation</DialogTitle>
            <DialogDescription>
              This writes generated files and patches anchors inside the mounted workspace. Review
              the planned actions before proceeding.
            </DialogDescription>
          </DialogHeader>
          <div className="max-h-60 space-y-1.5 overflow-auto py-2">
            {(preview?.file_previews ?? []).map((fp, idx) => (
              <div
                key={`${fp.path}-${idx}`}
                className="flex items-center justify-between gap-2 rounded border px-2 py-1 text-xs"
              >
                <span className="truncate font-mono">{fp.path}</span>
                <Badge variant={fp.action === "write" ? "default" : "outline"}>
                  {fp.action === "write" ? "CREATE" : "PATCH"}
                </Badge>
              </div>
            ))}
          </div>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmApplyOpen(false)}>
              Cancel
            </Button>
            <Button disabled={!preview?.valid || busy} onClick={() => void handleApply()}>
              Write Files to Workspace
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={confirmUncompileOpen} onOpenChange={setConfirmUncompileOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Confirm Spec Uncompile</DialogTitle>
            <DialogDescription>
              This removes generated files and anchored blocks for entity{" "}
              <code>{safeSlug}</code> (or the active YAML spec). Your YAML spec file is kept so you
              can regenerate later.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmUncompileOpen(false)}>
              Cancel
            </Button>
            <Button variant="destructive" disabled={busy} onClick={() => void handleUncompile()}>
              Remove Generated Files
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
