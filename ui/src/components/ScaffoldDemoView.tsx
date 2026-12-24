import { useCallback, useEffect, useState } from "react";
import {
  BellRing,
  CheckCircle2,
  Clock,
  ExternalLink,
  Flame,
  Play,
  RefreshCw,
  Sparkles,
  Square,
  Trash2,
  XCircle,
} from "lucide-react";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import { Progress } from "@/components/ui/progress";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";

interface DemoStepResult {
  component: string;
  ok: boolean;
  latency_ms: number;
  detail: string;
}

interface DemoE2eResponse {
  service: string;
  correlation_id: string;
  all_passed: boolean;
  total_ms: number;
  steps: DemoStepResult[];
}

interface JobDto {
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

const ACCENTS = [
  {
    name: "Indigo Pulse",
    gradient: "from-indigo-500 via-violet-500 to-fuchsia-500",
    ring: "border-indigo-500/40",
  },
  {
    name: "Emerald Neon",
    gradient: "from-emerald-500 via-teal-500 to-cyan-500",
    ring: "border-emerald-500/40",
  },
  {
    name: "Sunset Flame",
    gradient: "from-amber-500 via-orange-500 to-rose-500",
    ring: "border-orange-500/40",
  },
];

/**
 * Throwaway **Scaffold Demo** view showcasing vibrant light/dark palettes, live end-to-end
 * system execution, long-running & scheduled background jobs, provisional Alertmanager trigger,
 * and observability links. Remove cleanly via `./scripts/remove-demo.sh`.
 */
export function ScaffoldDemoView({
  dark,
  onToggleDark,
}: {
  dark: boolean;
  onToggleDark: (checked: boolean) => void;
}) {
  const [accentIdx, setAccentIdx] = useState(0);
  const [running, setRunning] = useState(false);
  const [report, setReport] = useState<DemoE2eResponse | null>(null);
  const [alertActive, setAlertActive] = useState(false);
  const [jobs, setJobs] = useState<JobDto[]>([]);
  const [error, setError] = useState<string | null>(null);

  const accent = ACCENTS[accentIdx];

  const loadJobs = useCallback(async () => {
    try {
      const res = await fetch("/demo/api/v1/demo/jobs");
      if (res.ok) setJobs((await res.json()) as JobDto[]);
    } catch {
      // keep silent during background polling
    }
  }, []);

  useEffect(() => {
    void loadJobs();
    const timer = window.setInterval(() => void loadJobs(), 2000);
    return () => window.clearInterval(timer);
  }, [loadJobs]);

  const runE2e = async () => {
    setRunning(true);
    setError(null);
    try {
      const res = await fetch("/demo/api/v1/demo/run-e2e", { method: "POST" });
      if (!res.ok) throw new Error(`Demo endpoint failed (${res.status})`);
      setReport((await res.json()) as DemoE2eResponse);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to run Scaffold Demo");
    } finally {
      setRunning(false);
    }
  };

  const enqueueJob = async (kind: "long" | "interval" | "cron") => {
    setError(null);
    const body =
      kind === "long"
        ? {
            name: "Demo Long Task (5 steps)",
            kind: "demo.long_task",
            schedule_type: "once",
            payload: { steps: 5 },
          }
        : kind === "interval"
          ? {
              name: "Interval Heartbeat (30s)",
              kind: "demo.scheduled_heartbeat",
              schedule_type: "interval",
              interval_secs: 30,
              payload: {},
            }
          : {
              name: "Cron Heartbeat (every min)",
              kind: "demo.scheduled_heartbeat",
              schedule_type: "cron",
              cron_expr: "0 * * * * *",
              payload: {},
            };
    try {
      const res = await fetch("/demo/api/v1/demo/jobs", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      if (!res.ok) throw new Error(`Failed to enqueue job (${res.status})`);
      await loadJobs();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Job enqueue failed");
    }
  };

  const cancelJob = async (id: string) => {
    setError(null);
    try {
      await fetch(`/demo/api/v1/demo/jobs/${encodeURIComponent(id)}/cancel`, { method: "POST" });
      await loadJobs();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Cancel failed");
    }
  };

  const toggleAlert = async (next: boolean) => {
    setError(null);
    try {
      const res = await fetch("/demo/api/v1/demo/alert", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ active: next }),
      });
      if (!res.ok) throw new Error(`Alert toggle failed (${res.status})`);
      setAlertActive(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to toggle demo alert");
    }
  };

  const passPct = report
    ? Math.round((report.steps.filter((s) => s.ok).length / report.steps.length) * 100)
    : 0;

  return (
    <div className="space-y-6">
      {/* Vibrant Hero Banner */}
      <div
        className={`relative overflow-hidden rounded-2xl bg-gradient-to-r ${accent.gradient} p-6 text-white shadow-lg`}
      >
        <div className="relative z-10 flex flex-wrap items-center justify-between gap-4">
          <div className="space-y-1.5">
            <div className="inline-flex items-center gap-2 rounded-full bg-white/20 px-3 py-1 text-xs font-semibold backdrop-blur">
              <Sparkles className="h-3.5 w-3.5" />
              Throwaway Service: Scaffold Demo
            </div>
            <h2 className="text-2xl font-bold tracking-tight">End-to-End Platform Showcase</h2>
            <p className="max-w-2xl text-sm text-white/90">
              Exercises OpenBao, PostgreSQL + pgvector, partitioned time-series, Valkey cache, NATS
              JetStream, ML flows, background/scheduled jobs, Async/Write Pools, Prometheus,
              Alertmanager, Grafana, and Tempo.
            </p>
          </div>
          <Button
            variant="secondary"
            onClick={() => void runE2e()}
            disabled={running}
            className="font-semibold shadow"
          >
            <Play className="h-4 w-4" />
            {running ? "Running E2E..." : "Run Full E2E Demo"}
          </Button>
        </div>
      </div>

      {/* Background & Scheduled Jobs */}
      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <CardTitle className="flex items-center gap-2">
                <Clock className="h-5 w-5" />
                Long-Running &amp; Scheduled Background Jobs (app-jobs)
              </CardTitle>
              <CardDescription>
                Hexagonal job engine with PostgreSQL persistence, progress tracking, retries, cron
                schedules, and cooperative cancellation.
              </CardDescription>
            </div>
            <div className="flex flex-wrap gap-2">
              <Button size="sm" onClick={() => void enqueueJob("long")}>
                <Play className="h-3.5 w-3.5" /> Run Long Task
              </Button>
              <Button size="sm" variant="outline" onClick={() => void enqueueJob("interval")}>
                <Clock className="h-3.5 w-3.5" /> Schedule 30s Interval
              </Button>
              <Button size="sm" variant="outline" onClick={() => void enqueueJob("cron")}>
                <Clock className="h-3.5 w-3.5" /> Schedule Cron (1m)
              </Button>
              <Button size="sm" variant="ghost" onClick={() => void loadJobs()}>
                <RefreshCw className="h-3.5 w-3.5" />
              </Button>
            </div>
          </div>
        </CardHeader>
        <CardContent>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Name</TableHead>
                <TableHead>Schedule</TableHead>
                <TableHead>Status</TableHead>
                <TableHead>Progress</TableHead>
                <TableHead className="text-right">Action</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {jobs.map((job) => (
                <TableRow key={job.id}>
                  <TableCell>
                    <div className="font-medium">{job.name}</div>
                    <div className="font-mono text-xs text-muted-foreground">{job.kind}</div>
                  </TableCell>
                  <TableCell className="font-mono text-xs">{job.schedule}</TableCell>
                  <TableCell>
                    <Badge
                      variant={
                        job.status === "succeeded"
                          ? "success"
                          : job.status === "failed"
                            ? "destructive"
                            : "secondary"
                      }
                    >
                      {job.status}
                    </Badge>
                  </TableCell>
                  <TableCell className="min-w-[160px]">
                    <div className="space-y-1">
                      <Progress value={job.progress_pct} />
                      <div className="text-[11px] text-muted-foreground">
                        {job.progress_pct}% {job.progress_message}
                      </div>
                    </div>
                  </TableCell>
                  <TableCell className="text-right">
                    {(job.status === "pending" || job.status === "running") && (
                      <Button size="sm" variant="ghost" onClick={() => void cancelJob(job.id)}>
                        <Square className="h-3.5 w-3.5 text-destructive" />
                      </Button>
                    )}
                  </TableCell>
                </TableRow>
              ))}
              {jobs.length === 0 && (
                <TableRow>
                  <TableCell colSpan={5} className="text-center text-muted-foreground">
                    No jobs queued yet. Trigger a long-running or scheduled job above.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      {/* Theme & Vibrant Palette Controls */}
      <Card className={accent.ring}>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div>
              <CardTitle>Vibrant Theme &amp; Alert Controls</CardTitle>
              <CardDescription>
                Preview light &amp; dark modes with live accent palettes and test provisional alerts.
              </CardDescription>
            </div>
            <div className="flex flex-wrap items-center gap-4">
              <div className="flex items-center gap-2">
                <Label htmlFor="demo-dark">Dark theme</Label>
                <Switch id="demo-dark" checked={dark} onCheckedChange={onToggleDark} />
              </div>
              <div className="flex items-center gap-2">
                <Label htmlFor="demo-alert" className="flex items-center gap-1">
                  <BellRing className="h-4 w-4 text-amber-500" />
                  Demo Alert
                </Label>
                <Switch
                  id="demo-alert"
                  checked={alertActive}
                  onCheckedChange={(v) => void toggleAlert(v)}
                />
              </div>
            </div>
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="flex flex-wrap gap-2">
            {ACCENTS.map((a, idx) => (
              <Button
                key={a.name}
                size="sm"
                variant={idx === accentIdx ? "default" : "outline"}
                onClick={() => setAccentIdx(idx)}
              >
                <span className={`h-3 w-3 rounded-full bg-gradient-to-r ${a.gradient}`} />
                {a.name}
              </Button>
            ))}
          </div>
          <Separator />
          <div className="flex flex-wrap gap-3 text-sm">
            <a
              href="/grafana/"
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 font-medium hover:bg-accent"
            >
              Grafana Dashboards &amp; Tempo <ExternalLink className="h-3.5 w-3.5" />
            </a>
            <a
              href="/prometheus/"
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 font-medium hover:bg-accent"
            >
              Prometheus <ExternalLink className="h-3.5 w-3.5" />
            </a>
            <a
              href="/alerts/"
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 font-medium hover:bg-accent"
            >
              Alertmanager <ExternalLink className="h-3.5 w-3.5" />
            </a>
            <a
              href="/openapi/demo.json"
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 font-medium hover:bg-accent"
            >
              Demo OpenAPI 3.1 <ExternalLink className="h-3.5 w-3.5" />
            </a>
          </div>
        </CardContent>
      </Card>

      {error && (
        <Alert variant="destructive">
          <AlertTitle>Demo Error</AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}

      {alertActive && (
        <Alert className="border-amber-500/60 bg-amber-500/10 text-amber-700 dark:text-amber-300">
          <AlertTitle className="flex items-center gap-2">
            <Flame className="h-4 w-4" />
            ScaffoldDemoAlertTriggered is ACTIVE
          </AlertTitle>
          <AlertDescription>
            Metric <code>scaffold_demo_alert_active = 1</code>. Prometheus will fire the alert into
            Alertmanager within ~15s.
          </AlertDescription>
        </Alert>
      )}

      {report && (
        <Card>
          <CardHeader>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <CardTitle>Live E2E Report ({report.total_ms} ms)</CardTitle>
                <CardDescription>
                  Correlation / Trace ID: <code>{report.correlation_id}</code>
                </CardDescription>
              </div>
              <Badge variant={report.all_passed ? "success" : "destructive"}>
                {report.all_passed ? "ALL PASSED" : "PARTIAL FAILURE"} ({passPct}%)
              </Badge>
            </div>
            <Progress value={passPct} className="mt-3" />
          </CardHeader>
          <CardContent>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Component</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead>Latency</TableHead>
                  <TableHead>Evidence</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {report.steps.map((s) => (
                  <TableRow key={s.component}>
                    <TableCell className="font-mono text-xs font-medium">{s.component}</TableCell>
                    <TableCell>
                      {s.ok ? (
                        <Badge variant="success" className="gap-1">
                          <CheckCircle2 className="h-3 w-3" /> PASS
                        </Badge>
                      ) : (
                        <Badge variant="destructive" className="gap-1">
                          <XCircle className="h-3 w-3" /> FAIL
                        </Badge>
                      )}
                    </TableCell>
                    <TableCell className="font-mono text-xs">{s.latency_ms} ms</TableCell>
                    <TableCell className="text-xs text-muted-foreground">{s.detail}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      )}

      <Alert>
        <AlertTitle className="flex items-center gap-2">
          <Trash2 className="h-4 w-4" />
          Easy Throwaway Removal
        </AlertTitle>
        <AlertDescription>
          When starting your production application, run <code>./scripts/remove-demo.sh</code> to
          strip the <strong>Scaffold Demo</strong> service cleanly.
        </AlertDescription>
      </Alert>
    </div>
  );
}
