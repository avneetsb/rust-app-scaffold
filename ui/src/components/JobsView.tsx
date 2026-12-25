import { useCallback, useEffect, useState } from "react";
import { Clock, History, Play, RefreshCw, Square } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input, Textarea } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Progress } from "@/components/ui/progress";
import { Select } from "@/components/ui/select";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { api, type CreateJobRequest, type JobDto, type JobRunDto } from "@/lib/api";

/** Production Background & Scheduled Jobs view (survives removing Scaffold Demo). */
export function JobsView({
  onError,
  onNotify,
}: {
  onError: (msg: string | null) => void;
  onNotify: (msg: string) => void;
}) {
  const [jobs, setJobs] = useState<JobDto[]>([]);
  const [name, setName] = useState("refresh-olap-now");
  const [kind, setKind] = useState("sys.refresh_olap_views");
  const [scheduleType, setScheduleType] = useState<"once" | "interval" | "cron">("once");
  const [intervalSecs, setIntervalSecs] = useState("300");
  const [cronExpr, setCronExpr] = useState("0 0 * * * *");
  const [payloadText, setPayloadText] = useState("{}");
  const [selectedJob, setSelectedJob] = useState<JobDto | null>(null);
  const [runs, setRuns] = useState<JobRunDto[]>([]);
  const [submitting, setSubmitting] = useState(false);

  const loadJobs = useCallback(async () => {
    try {
      setJobs(await api.listJobs());
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to load background jobs");
    }
  }, [onError]);

  const hasActive = jobs.some((j) => j.status === "pending" || j.status === "running");

  useEffect(() => {
    void loadJobs();
    const timer = window.setInterval(() => {
      if (!document.hidden) {
        void loadJobs();
      }
    }, hasActive ? 2000 : 15000);
    return () => window.clearInterval(timer);
  }, [loadJobs, hasActive]);

  const handleEnqueue = async (e: React.FormEvent) => {
    e.preventDefault();
    onError(null);
    let parsedPayload: Record<string, unknown> = {};
    try {
      parsedPayload = JSON.parse(payloadText || "{}") as Record<string, unknown>;
    } catch {
      onError("Job payload must be valid JSON.");
      return;
    }
    const req: CreateJobRequest = {
      name: name.trim(),
      kind: kind.trim(),
      schedule_type: scheduleType,
      interval_secs:
        scheduleType === "interval" ? Math.max(1, Number.parseInt(intervalSecs, 10) || 60) : null,
      cron_expr: scheduleType === "cron" ? cronExpr.trim() : null,
      max_attempts: 3,
      payload: parsedPayload,
    };
    setSubmitting(true);
    try {
      await api.createJob(req);
      await loadJobs();
      onNotify(`Enqueued job "${req.name}".`);
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to enqueue job");
    } finally {
      setSubmitting(false);
    }
  };

  const handleCancel = async (job: JobDto) => {
    onError(null);
    try {
      await api.cancelJob(job.id);
      await loadJobs();
      onNotify(`Requested cancellation for "${job.name}".`);
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to cancel job");
    }
  };

  const handleShowRuns = async (job: JobDto) => {
    onError(null);
    setSelectedJob(job);
    try {
      setRuns(await api.listJobRuns(job.id));
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to load run history");
    }
  };

  return (
    <div className="space-y-6">
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <Clock className="h-5 w-5" />
            Enqueue Background or Scheduled Job
          </CardTitle>
          <CardDescription>
            Dispatched through production <code>api-gateway</code> and executed by{" "}
            <code>event-worker</code>.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form onSubmit={(e) => void handleEnqueue(e)} className="grid gap-4 md:grid-cols-3">
            <div className="space-y-1.5">
              <Label htmlFor="job-name">Job Name</Label>
              <Input
                id="job-name"
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="nightly-summary"
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="job-kind">Handler Kind</Label>
              <Input
                id="job-kind"
                required
                list="job-kind-presets"
                value={kind}
                onChange={(e) => setKind(e.target.value)}
                placeholder="sys.refresh_olap_views"
              />
              <datalist id="job-kind-presets">
                <option value="sys.ensure_partitions" />
                <option value="sys.refresh_olap_views" />
                <option value="sys.purge_expired_trash" />
              </datalist>
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="job-schedule">Schedule</Label>
              <Select
                id="job-schedule"
                value={scheduleType}
                onChange={(e) => setScheduleType(e.target.value as "once" | "interval" | "cron")}
              >
                <option value="once">Run once immediately</option>
                <option value="interval">Repeat on interval (seconds)</option>
                <option value="cron">Repeat on cron expression</option>
              </Select>
            </div>
            {scheduleType === "interval" && (
              <div className="space-y-1.5">
                <Label htmlFor="job-interval">Interval (seconds)</Label>
                <Input
                  id="job-interval"
                  type="number"
                  min={1}
                  value={intervalSecs}
                  onChange={(e) => setIntervalSecs(e.target.value)}
                />
              </div>
            )}
            {scheduleType === "cron" && (
              <div className="space-y-1.5">
                <Label htmlFor="job-cron">Cron Expression (6-field)</Label>
                <Input
                  id="job-cron"
                  value={cronExpr}
                  onChange={(e) => setCronExpr(e.target.value)}
                  placeholder="0 0 * * * *"
                />
              </div>
            )}
            <div className="space-y-1.5 md:col-span-2">
              <Label htmlFor="job-payload">JSON Payload</Label>
              <Textarea
                id="job-payload"
                value={payloadText}
                onChange={(e) => setPayloadText(e.target.value)}
                className="min-h-16 font-mono text-xs"
              />
            </div>
            <div className="flex items-end">
              <Button type="submit" disabled={submitting} className="w-full md:w-auto">
                <Play className="h-4 w-4" /> Enqueue Job
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div className="flex items-center justify-between">
            <div>
              <CardTitle>Background Jobs ({jobs.length})</CardTitle>
              <CardDescription>
                Live queue status (polls every 2s while active, 15s when idle).
              </CardDescription>
            </div>
            <Button
              size="sm"
              variant="outline"
              aria-label="Refresh jobs"
              onClick={() => void loadJobs()}
            >
              <RefreshCw className="h-3.5 w-3.5" /> Refresh
            </Button>
          </div>
        </CardHeader>
        <CardContent>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Name / Kind</TableHead>
                <TableHead>Schedule</TableHead>
                <TableHead>Status</TableHead>
                <TableHead>Progress</TableHead>
                <TableHead className="text-right">Actions</TableHead>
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
                  <TableCell className="space-x-1 text-right">
                    <Button
                      size="sm"
                      variant="ghost"
                      aria-label={`View run history for ${job.name}`}
                      onClick={() => void handleShowRuns(job)}
                    >
                      <History className="h-3.5 w-3.5" />
                    </Button>
                    {(job.status === "pending" || job.status === "running") && (
                      <Button
                        size="sm"
                        variant="ghost"
                        aria-label={`Cancel job ${job.name}`}
                        onClick={() => void handleCancel(job)}
                      >
                        <Square className="h-3.5 w-3.5 text-destructive" />
                      </Button>
                    )}
                  </TableCell>
                </TableRow>
              ))}
              {jobs.length === 0 && (
                <TableRow>
                  <TableCell colSpan={5} className="text-center text-muted-foreground">
                    No background jobs found yet.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      {selectedJob && (
        <Card>
          <CardHeader>
            <div className="flex items-center justify-between">
              <div>
                <CardTitle className="text-base">
                  Run History — {selectedJob.name}
                </CardTitle>
                <CardDescription className="font-mono text-xs">{selectedJob.id}</CardDescription>
              </div>
              <Button size="sm" variant="outline" onClick={() => setSelectedJob(null)}>
                Close
              </Button>
            </div>
          </CardHeader>
          <CardContent>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Attempt</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead>Started</TableHead>
                  <TableHead>Detail</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {runs.map((run) => (
                  <TableRow key={run.id}>
                    <TableCell className="font-mono text-xs">#{run.attempt}</TableCell>
                    <TableCell>
                      <Badge
                        variant={
                          run.status === "succeeded"
                            ? "success"
                            : run.status === "failed"
                              ? "destructive"
                              : "secondary"
                        }
                      >
                        {run.status}
                      </Badge>
                    </TableCell>
                    <TableCell className="text-xs text-muted-foreground">
                      {new Date(run.started_at).toLocaleString()}
                    </TableCell>
                    <TableCell className="max-w-md truncate font-mono text-xs">
                      {run.error_message ?? JSON.stringify(run.output)}
                    </TableCell>
                  </TableRow>
                ))}
                {runs.length === 0 && (
                  <TableRow>
                    <TableCell colSpan={4} className="text-center text-muted-foreground">
                      No execution runs recorded yet.
                    </TableCell>
                  </TableRow>
                )}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      )}
    </div>
  );
}
