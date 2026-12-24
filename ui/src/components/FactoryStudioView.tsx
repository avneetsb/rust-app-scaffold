import { useMemo, useState } from "react";
import { CheckCircle2, Copy, HeartPulse, ShieldAlert, Wand2 } from "lucide-react";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import type { HealthStatus } from "@/lib/api";

/**
 * Zero-terminal **Factory Studio** view for solo non-technical builders:
 * 1. Plain-English Health & Incident Translator (works even when Grafana `--profile obs` is off)
 * 2. Guided Feature Spec Builder generating copy-ready YAML + `cargo factory` command + small-model prompt
 */
export function FactoryStudioView({ health }: { health: HealthStatus | null }) {
  const [featureName, setFeatureName] = useState("expense");
  const [fields, setFields] = useState("title:string,amount:f64,category:string");
  const [includeJob, setIncludeJob] = useState(true);
  const [includeNotify, setIncludeNotify] = useState(true);
  const [copied, setCopied] = useState(false);

  const safeSlug = useMemo(
    () =>
      featureName
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9_]+/g, "_")
        .replace(/^_+|_+$/g, "") || "entity",
    [featureName],
  );

  const generatedSpec = useMemo(() => {
    const fieldLines = fields
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean)
      .map((f) => `  - ${f}`)
      .join("\n");
    return [
      `# FeatureSpec: ${safeSlug}`,
      `entity: ${safeSlug}`,
      `fields:`,
      fieldLines || "  - title:string",
      `scheduled_job: ${includeJob ? `nightly_${safeSlug}_summary (cron: "0 0 8 * * *")` : "none"}`,
      `notify_owner: ${includeNotify}`,
      ``,
      `# 1. Scaffold deterministically (zero LLM boilerplate):`,
      `cargo factory snapshot --label before-${safeSlug}`,
      `cargo factory scaffold-entity --name ${safeSlug} --fields "${fields}"`,
      includeJob ? `cargo factory scaffold-job --name nightly_${safeSlug}_summary` : "",
      ``,
      `# 2. Small-model prompt (Qwen4 35B-A3B / Haiku / Hydrogen / Luna):`,
      `"Run 'cargo factory context --task \\"Implement ${safeSlug}\\" --budget 4000', wire the generated migration and endpoints using app-pools + observe_router, run 'cargo factory openapi-export && cargo factory codegen-ts', and pass './scripts/policy-proxy.sh && cargo factory verify --json'."`,
    ]
      .filter(Boolean)
      .join("\n");
  }, [safeSlug, fields, includeJob, includeNotify]);

  const degraded = (health?.checks ?? []).filter((c) => !c.ok);

  const handleCopy = async () => {
    await navigator.clipboard.writeText(generatedSpec);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1800);
  };

  return (
    <div className="space-y-6">
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <HeartPulse className="h-5 w-5" />
            Plain-English System Health
          </CardTitle>
          <CardDescription>
            Human-readable status of your personal stack — works even in lean mode without Grafana.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {degraded.length === 0 ? (
            <Alert variant="success">
              <AlertTitle className="flex items-center gap-2">
                <CheckCircle2 className="h-4 w-4" />
                All Core Systems Healthy
              </AlertTitle>
              <AlertDescription>
                Database, cache, message queue, and secret vault are all responding normally. Run{" "}
                <code>make backup</code> anytime to create a safe restore archive.
              </AlertDescription>
            </Alert>
          ) : (
            <Alert variant="destructive">
              <AlertTitle className="flex items-center gap-2">
                <ShieldAlert className="h-4 w-4" />
                {degraded.length} Component(s) Need Attention
              </AlertTitle>
              <AlertDescription>
                Issues detected in:{" "}
                {degraded.map((d) => `${d.name} (${d.detail ?? "unreachable"})`).join(", ")}. Run{" "}
                <code>cargo factory doctor</code> for guided repair.
              </AlertDescription>
            </Alert>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <CardTitle className="flex items-center gap-2">
                <Wand2 className="h-5 w-5" />
                Guided Feature Spec Builder (No-Code Intake)
              </CardTitle>
              <CardDescription>
                Describe what you want to track; copy the deterministic commands &amp; compact prompt
                into Pi, DeepSeek harness, OpenHands, or your local Qwen4 agent.
              </CardDescription>
            </div>
            <Badge variant="secondary">Small-Model Optimized</Badge>
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid gap-4 md:grid-cols-2">
            <div className="space-y-1.5">
              <Label htmlFor="studio-entity">What are you tracking? (singular name)</Label>
              <Input
                id="studio-entity"
                value={featureName}
                onChange={(e) => setFeatureName(e.target.value)}
                placeholder="expense"
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="studio-fields">Fields (name:type — string, text, i64, f64, bool, json)</Label>
              <Input
                id="studio-fields"
                value={fields}
                onChange={(e) => setFields(e.target.value)}
                placeholder="title:string,amount:f64,paid:bool"
              />
            </div>
          </div>

          <div className="flex flex-wrap gap-6">
            <div className="flex items-center gap-2">
              <Switch id="studio-job" checked={includeJob} onCheckedChange={setIncludeJob} />
              <Label htmlFor="studio-job">Include nightly scheduled summary job</Label>
            </div>
            <div className="flex items-center gap-2">
              <Switch id="studio-notify" checked={includeNotify} onCheckedChange={setIncludeNotify} />
              <Label htmlFor="studio-notify">Notify my phone (ntfy / webhook)</Label>
            </div>
          </div>

          <div className="relative">
            <pre className="max-h-80 overflow-auto rounded-lg border bg-muted p-4 font-mono text-xs">
              {generatedSpec}
            </pre>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => void handleCopy()}
              className="absolute right-3 top-3"
            >
              <Copy className="h-3.5 w-3.5" />
              {copied ? "Copied!" : "Copy Spec & Prompt"}
            </Button>
          </div>
        </CardContent>
      </Card>
    </div>
  );
}
