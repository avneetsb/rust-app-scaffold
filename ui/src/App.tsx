import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Activity,
  Box,
  Brain,
  Database,
  Download,
  FileCode2,
  History,
  Lock,
  LogOut,
  Moon,
  Palette,
  Plus,
  RefreshCw,
  RotateCcw,
  // DEMO_BEGIN
  Sparkles,
  // DEMO_END
  Sun,
  Trash2,
  Wand2,
} from "lucide-react";
import { DesignSystemView } from "@/components/DesignSystemView";
import { FactoryStudioView } from "@/components/FactoryStudioView";
// DEMO_BEGIN
import { ScaffoldDemoView } from "@/components/ScaffoldDemoView";
// DEMO_END
// FACTORY_ANCHOR:ui_imports
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input, Textarea } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  api,
  type AuditEntryDto,
  type EmbedResponse,
  type HealthStatus,
  type ItemDto,
  type PlatformMeta,
  type TrashRecordDto,
} from "@/lib/api";

export function App() {
  const [dark, setDark] = useState<boolean>(() => {
    try {
      return localStorage.getItem("theme") !== "light";
    } catch {
      return true;
    }
  });
  const [authedUser, setAuthedUser] = useState<string | null>(null);
  const [authChecked, setAuthChecked] = useState(false);
  const [loginUser, setLoginUser] = useState("");
  const [loginPass, setLoginPass] = useState("");
  const [meta, setMeta] = useState<PlatformMeta | null>(null);
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [items, setItems] = useState<ItemDto[]>([]);
  const [totalItems, setTotalItems] = useState(0);
  const [auditLogs, setAuditLogs] = useState<AuditEntryDto[]>([]);
  const [trashRecords, setTrashRecords] = useState<TrashRecordDto[]>([]);
  const [exportNote, setExportNote] = useState<string | null>(null);
  const [models, setModels] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [isOnline, setIsOnline] = useState<boolean>(() =>
    typeof navigator === "undefined" ? true : navigator.onLine,
  );

  // Items form
  const [itemName, setItemName] = useState("");
  const [itemDesc, setItemDesc] = useState("");
  const [search, setSearch] = useState("");

  // ML state
  const [mlTextA, setMlTextA] = useState("rust docker vector database");
  const [mlTextB, setMlTextB] = useState("containerized rust postgres pgvector");
  const [embedA, setEmbedA] = useState<EmbedResponse | null>(null);
  const [similarity, setSimilarity] = useState<number | null>(null);

  // API & metrics preview
  const [openApiPreview, setOpenApiPreview] = useState<string>("");
  const [metricsPreview, setMetricsPreview] = useState<string>("");

  useEffect(() => {
    document.documentElement.classList.toggle("dark", dark);
    try {
      localStorage.setItem("theme", dark ? "dark" : "light");
    } catch {
      // Ignore storage errors (private browsing / strict policies).
    }
  }, [dark]);

  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const me = await api.me();
      setAuthedUser(me.subject);
      setAuthChecked(true);
    } catch (err) {
      setAuthedUser(null);
      setAuthChecked(true);
      const msg = err instanceof Error ? err.message : "Authentication required";
      if (!msg.toLowerCase().includes("authentication") && !msg.includes("401")) {
        setError(msg);
      }
      setLoading(false);
      return;
    }

    try {
      const [mRes, hRes, listRes, modRes, auditRes, trashRes] = await Promise.allSettled([
        api.meta(),
        api.readyz(),
        api.listItems(1, 50),
        api.listModels(),
        api.listAudit(25),
        api.listTrash(25),
      ]);
      const warnings: string[] = [];
      if (mRes.status === "fulfilled") {
        setMeta(mRes.value);
        document.title = `${mRes.value.project_name} — ${mRes.value.services.ui}`;
      } else {
        warnings.push("platform metadata");
      }
      if (hRes.status === "fulfilled") {
        setHealth(hRes.value);
      } else {
        warnings.push("readiness checks");
      }
      if (listRes.status === "fulfilled") {
        setItems(listRes.value.items);
        setTotalItems(listRes.value.total);
      } else {
        warnings.push("items");
      }
      if (modRes.status === "fulfilled") {
        setModels(modRes.value.models);
      } else {
        warnings.push("ml-service");
      }
      if (auditRes.status === "fulfilled") {
        setAuditLogs(auditRes.value);
      }
      if (trashRes.status === "fulfilled") {
        setTrashRecords(trashRes.value);
      }
      if (warnings.length > 0) {
        setError(`Degraded services (still signed in): ${warnings.join(", ")}`);
      }
    } finally {
      setLoading(false);
    }
  }, []);

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      const res = await api.login(loginUser, loginPass);
      setAuthedUser(res.subject);
      setLoginPass("");
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Invalid credentials");
    }
  };

  const handleLogout = async () => {
    await api.logout();
    setAuthedUser(null);
  };

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    const onOnline = () => setIsOnline(true);
    const onOffline = () => setIsOnline(false);
    window.addEventListener("online", onOnline);
    window.addEventListener("offline", onOffline);
    return () => {
      window.removeEventListener("online", onOnline);
      window.removeEventListener("offline", onOffline);
    };
  }, []);

  const filteredItems = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (i) => i.name.toLowerCase().includes(q) || i.description.toLowerCase().includes(q),
    );
  }, [items, search]);

  const handleCreateItem = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      await api.createItem({ name: itemName, description: itemDesc });
      setItemName("");
      setItemDesc("");
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create item");
    }
  };

  const handleExportItems = async (format: "csv" | "json" | "ndjson") => {
    setError(null);
    setExportNote(null);
    try {
      const { blob, filename, exportedRows } = await api.exportItems(format);
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = filename;
      document.body.appendChild(link);
      link.click();
      link.remove();
      URL.revokeObjectURL(url);
      setExportNote(`Exported ${exportedRows} row(s) as ${filename}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to export items");
    }
  };

  const handleRestoreTrash = async (id: string) => {
    setError(null);
    try {
      await api.restoreTrash(id);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to restore trashed item");
    }
  };

  const handleDeleteItem = async (id: string) => {
    setError(null);
    try {
      await api.deleteItem(id);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to delete item");
    }
  };

  const handleRunMl = async () => {
    setError(null);
    try {
      const [a, b] = await Promise.all([
        api.embed(mlTextA, models[0]),
        api.embed(mlTextB, models[0]),
      ]);
      setEmbedA(a);
      const sim = await api.similarity(a.embedding, b.embedding);
      setSimilarity(sim.cosine_similarity);
    } catch (err) {
      setError(err instanceof Error ? err.message : "ML flow failed");
    }
  };

  const handleLoadOpenApi = async (path: "/openapi.json" | "/openapi/ml.json") => {
    setError(null);
    try {
      const doc = await api.openApi(path);
      setOpenApiPreview(JSON.stringify(doc, null, 2));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to fetch OpenAPI spec");
    }
  };

  const handleLoadMetrics = async () => {
    setError(null);
    try {
      setMetricsPreview(await api.metricsText());
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to fetch metrics");
    }
  };

  const projectName = meta?.project_name ?? "rust-app-scaffold";

  if (authChecked && !authedUser) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-background p-4 text-foreground">
        <Card className="w-full max-w-sm">
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <Lock className="h-5 w-5" />
              Owner Sign In
            </CardTitle>
            <CardDescription>
              Protected by single-owner <code>app-auth</code> session cookies.
            </CardDescription>
          </CardHeader>
          <CardContent>
            {error && (
              <Alert variant="destructive" className="mb-4">
                <AlertDescription>{error}</AlertDescription>
              </Alert>
            )}
            <form onSubmit={(e) => void handleLogin(e)} className="space-y-4">
              <div className="space-y-1.5">
                <Label htmlFor="login-user">Username</Label>
                <Input
                  id="login-user"
                  value={loginUser}
                  onChange={(e) => setLoginUser(e.target.value)}
                  placeholder="OWNER_USERNAME from .env"
                  required
                />
              </div>
              <div className="space-y-1.5">
                <Label htmlFor="login-pass">Password</Label>
                <Input
                  id="login-pass"
                  type="password"
                  value={loginPass}
                  onChange={(e) => setLoginPass(e.target.value)}
                  placeholder="OWNER_PASSWORD from .env"
                  required
                />
              </div>
              <Button type="submit" className="w-full">
                Sign In
              </Button>
            </form>
          </CardContent>
        </Card>
      </div>
    );
  }

  return (
    <div className="min-h-screen bg-background text-foreground">
      <header className="sticky top-0 z-40 border-b bg-background/95 backdrop-blur">
        <div className="mx-auto flex h-14 max-w-6xl items-center justify-between px-4 sm:px-6">
          <div className="flex items-center gap-3">
            <Box className="h-5 w-5" />
            <span className="font-semibold tracking-tight">{projectName}</span>
            <Badge variant="secondary">{meta?.environment ?? "dev"}</Badge>
            <Badge variant={health?.status === "ok" ? "success" : "warning"}>
              {health?.status ?? "loading"}
            </Badge>
          </div>
          <div className="flex items-center gap-2">
            <Button variant="outline" size="sm" onClick={() => void refresh()} disabled={loading}>
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
              Refresh
            </Button>
            <Button
              variant="ghost"
              size="icon"
              aria-label="Toggle theme"
              onClick={() => setDark((d) => !d)}
            >
              {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </Button>
            {authedUser && (
              <Button variant="ghost" size="sm" onClick={() => void handleLogout()}>
                <LogOut className="h-3.5 w-3.5" />
                {authedUser}
              </Button>
            )}
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-6xl space-y-6 px-4 py-6 sm:px-6">
        {!isOnline && (
          <Alert>
            <AlertTitle>Offline Mode</AlertTitle>
            <AlertDescription>
              You are offline — showing cached UI shell; actions will resume once reconnected.
            </AlertDescription>
          </Alert>
        )}
        {error && (
          <Alert variant="destructive">
            <AlertTitle>Operation Error</AlertTitle>
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}

        <Tabs defaultValue="overview">
          <TabsList className="flex flex-wrap">
            <TabsTrigger value="overview">
              <Activity className="h-4 w-4" /> Overview
            </TabsTrigger>
            <TabsTrigger value="items">
              <Database className="h-4 w-4" /> Items ({totalItems})
            </TabsTrigger>
            <TabsTrigger value="ml">
              <Brain className="h-4 w-4" /> ML Flows
            </TabsTrigger>
            <TabsTrigger value="api">
              <FileCode2 className="h-4 w-4" /> API &amp; Metrics
            </TabsTrigger>
            <TabsTrigger value="design">
              <Palette className="h-4 w-4" /> Design System
            </TabsTrigger>
            {/* DEMO_BEGIN */}
            <TabsTrigger value="demo">
              <Sparkles className="h-4 w-4" /> Scaffold Demo
            </TabsTrigger>
            {/* DEMO_END */}
            <TabsTrigger value="studio">
              <Wand2 className="h-4 w-4" /> Factory Studio
            </TabsTrigger>
            {/* FACTORY_ANCHOR:ui_tabs */}
          </TabsList>

          <TabsContent value="overview" className="space-y-6">
            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
              {(health?.checks ?? []).map((chk) => (
                <Card key={chk.name}>
                  <CardHeader className="pb-2">
                    <CardDescription className="uppercase">{chk.name}</CardDescription>
                    <CardTitle className="flex items-center justify-between text-xl">
                      <span>{chk.ok ? "Ready" : "Down"}</span>
                      <Badge variant={chk.ok ? "success" : "destructive"}>
                        {chk.ok ? "OK" : "ERR"}
                      </Badge>
                    </CardTitle>
                  </CardHeader>
                  <CardContent>
                    <p className="text-xs text-muted-foreground">{chk.detail ?? "Pooled & healthy"}</p>
                  </CardContent>
                </Card>
              ))}
            </div>

            <div className="grid gap-6 md:grid-cols-2">
              <Card>
                <CardHeader>
                  <CardTitle>Dynamic Microservice Topology</CardTitle>
                  <CardDescription>
                    Container names derive automatically from <code>PROJECT_NAME</code> &amp; service names.
                  </CardDescription>
                </CardHeader>
                <CardContent>
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>Role</TableHead>
                        <TableHead>Configured Name</TableHead>
                        <TableHead>Container</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {meta &&
                        Object.entries(meta.services).map(([role, name]) => (
                          <TableRow key={role}>
                            <TableCell className="font-medium">{role}</TableCell>
                            <TableCell className="font-mono text-xs">{name}</TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground">
                              {meta.project_name}-{name}
                            </TableCell>
                          </TableRow>
                        ))}
                    </TableBody>
                  </Table>
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle>Registered ML Models</CardTitle>
                  <CardDescription>Served by the isolated pure-Rust ML microservice.</CardDescription>
                </CardHeader>
                <CardContent className="space-y-2">
                  {models.map((m) => (
                    <div
                      key={m}
                      className="flex items-center justify-between rounded-md border px-3 py-2 text-sm"
                    >
                      <span className="font-mono">{m}</span>
                      <Badge variant="success">Active</Badge>
                    </div>
                  ))}
                  {models.length === 0 && (
                    <p className="text-sm text-muted-foreground">No models loaded.</p>
                  )}
                </CardContent>
              </Card>
            </div>
          </TabsContent>

          <TabsContent value="items" className="space-y-6">
            <Card>
              <CardHeader>
                <CardTitle>Create Item</CardTitle>
                <CardDescription>
                  Persists to PostgreSQL, warms Valkey cache, and emits a NATS JetStream event.
                </CardDescription>
              </CardHeader>
              <CardContent>
                <form onSubmit={(e) => void handleCreateItem(e)} className="grid gap-4 md:grid-cols-3">
                  <div className="space-y-1.5">
                    <Label htmlFor="item-name">Name</Label>
                    <Input
                      id="item-name"
                      required
                      value={itemName}
                      onChange={(e) => setItemName(e.target.value)}
                      placeholder="edge-node-01"
                    />
                  </div>
                  <div className="space-y-1.5">
                    <Label htmlFor="item-desc">Description</Label>
                    <Input
                      id="item-desc"
                      value={itemDesc}
                      onChange={(e) => setItemDesc(e.target.value)}
                      placeholder="Telemetry ingestion node"
                    />
                  </div>
                  <div className="flex items-end">
                    <Button type="submit" className="w-full md:w-auto">
                      <Plus className="h-4 w-4" /> Create Item
                    </Button>
                  </div>
                </form>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <CardTitle>Items ({filteredItems.length})</CardTitle>
                    <CardDescription>Backed by SeaORM repository + Valkey read-through cache.</CardDescription>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void handleExportItems("csv")}
                    >
                      <Download className="h-3.5 w-3.5" /> CSV
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void handleExportItems("json")}
                    >
                      <Download className="h-3.5 w-3.5" /> JSON
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void handleExportItems("ndjson")}
                    >
                      <Download className="h-3.5 w-3.5" /> NDJSON
                    </Button>
                    <Input
                      className="max-w-xs"
                      placeholder="Filter items..."
                      value={search}
                      onChange={(e) => setSearch(e.target.value)}
                    />
                  </div>
                </div>
                {exportNote && (
                  <p className="mt-2 text-xs text-muted-foreground">{exportNote}</p>
                )}
              </CardHeader>
              <CardContent>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Name</TableHead>
                      <TableHead>Description</TableHead>
                      <TableHead>ID</TableHead>
                      <TableHead className="text-right">Action</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {filteredItems.map((item) => (
                      <TableRow key={item.id}>
                        <TableCell className="font-medium">{item.name}</TableCell>
                        <TableCell className="text-muted-foreground">{item.description}</TableCell>
                        <TableCell className="font-mono text-xs">{item.id.slice(0, 8)}…</TableCell>
                        <TableCell className="text-right">
                          <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => void handleDeleteItem(item.id)}
                          >
                            <Trash2 className="h-4 w-4 text-destructive" />
                          </Button>
                        </TableCell>
                      </TableRow>
                    ))}
                    {filteredItems.length === 0 && (
                      <TableRow>
                        <TableCell colSpan={4} className="text-center text-muted-foreground">
                          No items yet. Create one above.
                        </TableCell>
                      </TableRow>
                    )}
                  </TableBody>
                </Table>
              </CardContent>
            </Card>

            <div className="grid gap-6 lg:grid-cols-2">
              <Card>
                <CardHeader>
                  <CardTitle className="flex items-center gap-2 text-base">
                    <Trash2 className="h-4 w-4" />
                    Trash Bin ({trashRecords.filter((t) => !t.restored_at).length})
                  </CardTitle>
                  <CardDescription>
                    30-day soft-delete snapshots with one-click restore.
                  </CardDescription>
                </CardHeader>
                <CardContent>
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>Entity</TableHead>
                        <TableHead>Deleted</TableHead>
                        <TableHead className="text-right">Action</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {trashRecords.map((rec) => (
                        <TableRow key={rec.id}>
                          <TableCell className="font-mono text-xs">
                            {rec.entity_type}:{rec.entity_id.slice(0, 8)}
                          </TableCell>
                          <TableCell className="text-xs text-muted-foreground">
                            {new Date(rec.deleted_at).toLocaleString()}
                          </TableCell>
                          <TableCell className="text-right">
                            {rec.restored_at ? (
                              <Badge variant="secondary">Restored</Badge>
                            ) : (
                              <Button
                                size="sm"
                                variant="outline"
                                onClick={() => void handleRestoreTrash(rec.id)}
                              >
                                <RotateCcw className="h-3.5 w-3.5" /> Restore
                              </Button>
                            )}
                          </TableCell>
                        </TableRow>
                      ))}
                      {trashRecords.length === 0 && (
                        <TableRow>
                          <TableCell colSpan={3} className="text-center text-muted-foreground">
                            Trash bin is empty.
                          </TableCell>
                        </TableRow>
                      )}
                    </TableBody>
                  </Table>
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle className="flex items-center gap-2 text-base">
                    <History className="h-4 w-4" />
                    Recent Audit Log ({auditLogs.length})
                  </CardTitle>
                  <CardDescription>
                    Immutable log of item mutations and restores.
                  </CardDescription>
                </CardHeader>
                <CardContent>
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>Action</TableHead>
                        <TableHead>Entity</TableHead>
                        <TableHead>Actor</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {auditLogs.map((entry) => (
                        <TableRow key={entry.id}>
                          <TableCell>
                            <Badge variant="outline">{entry.action}</Badge>
                          </TableCell>
                          <TableCell className="font-mono text-xs">
                            {entry.entity_type}:{entry.entity_id.slice(0, 8)}
                          </TableCell>
                          <TableCell className="text-xs text-muted-foreground">
                            {entry.actor}
                          </TableCell>
                        </TableRow>
                      ))}
                      {auditLogs.length === 0 && (
                        <TableRow>
                          <TableCell colSpan={3} className="text-center text-muted-foreground">
                            No audit entries recorded yet.
                          </TableCell>
                        </TableRow>
                      )}
                    </TableBody>
                  </Table>
                </CardContent>
              </Card>
            </div>
          </TabsContent>

          <TabsContent value="ml" className="space-y-6">
            <Card>
              <CardHeader>
                <CardTitle>Embeddings &amp; Cosine Similarity</CardTitle>
                <CardDescription>
                  Executes pure-Rust inference flows through <code>/ml/api/v1/embed</code> and{" "}
                  <code>/ml/api/v1/similarity</code>.
                </CardDescription>
              </CardHeader>
              <CardContent className="space-y-4">
                <div className="grid gap-4 md:grid-cols-2">
                  <div className="space-y-1.5">
                    <Label htmlFor="ml-a">Text A</Label>
                    <Textarea
                      id="ml-a"
                      value={mlTextA}
                      onChange={(e) => setMlTextA(e.target.value)}
                    />
                  </div>
                  <div className="space-y-1.5">
                    <Label htmlFor="ml-b">Text B</Label>
                    <Textarea
                      id="ml-b"
                      value={mlTextB}
                      onChange={(e) => setMlTextB(e.target.value)}
                    />
                  </div>
                </div>
                <Button onClick={() => void handleRunMl()}>
                  <Brain className="h-4 w-4" /> Compute Embeddings &amp; Similarity
                </Button>

                {similarity !== null && (
                  <div className="space-y-4 rounded-lg border p-4">
                    <div className="flex items-center justify-between">
                      <span className="text-sm font-medium">Cosine Similarity Score</span>
                      <Badge variant="default" className="font-mono text-sm">
                        {similarity.toFixed(4)}
                      </Badge>
                    </div>
                    {embedA && (
                      <div className="space-y-2">
                        <p className="text-xs text-muted-foreground">
                          Vector A ({embedA.dimension}d, model: {embedA.model})
                        </p>
                        <div className="grid grid-cols-8 gap-1.5 sm:grid-cols-16">
                          {embedA.embedding.map((val, idx) => (
                            <div key={idx} className="flex flex-col items-center gap-1">
                              <div className="flex h-16 w-full items-end rounded bg-muted p-0.5">
                                <div
                                  className={`w-full rounded-xs ${val >= 0 ? "bg-primary" : "bg-destructive"}`}
                                  style={{ height: `${Math.min(100, Math.abs(val) * 140)}%` }}
                                />
                              </div>
                              <span className="font-mono text-[10px] text-muted-foreground">
                                {idx}
                              </span>
                            </div>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>
                )}
              </CardContent>
            </Card>

          </TabsContent>

          <TabsContent value="api" className="space-y-6">
            <Card>
              <CardHeader>
                <CardTitle>OpenAPI 3.1 Contracts &amp; Prometheus Metrics</CardTitle>
                <CardDescription>Inspect live machine-readable specs from the running microservices.</CardDescription>
              </CardHeader>
              <CardContent className="space-y-4">
                <div className="flex flex-wrap gap-2">
                  <Button variant="outline" onClick={() => void handleLoadOpenApi("/openapi.json")}>
                    Load API Gateway OpenAPI
                  </Button>
                  <Button
                    variant="outline"
                    onClick={() => void handleLoadOpenApi("/openapi/ml.json")}
                  >
                    Load ML Service OpenAPI
                  </Button>
                  <Button variant="outline" onClick={() => void handleLoadMetrics()}>
                    Load /metrics
                  </Button>
                </div>
                {openApiPreview && (
                  <pre className="max-h-96 overflow-auto rounded-lg border bg-muted p-4 font-mono text-xs">
                    {openApiPreview}
                  </pre>
                )}
                {metricsPreview && (
                  <pre className="max-h-72 overflow-auto rounded-lg border bg-muted p-4 font-mono text-xs">
                    {metricsPreview}
                  </pre>
                )}
              </CardContent>
            </Card>

          </TabsContent>

          <TabsContent value="design">
            <DesignSystemView dark={dark} onToggleDark={setDark} />
          </TabsContent>

          {/* DEMO_BEGIN */}
          <TabsContent value="demo">
            <ScaffoldDemoView dark={dark} onToggleDark={setDark} />
          </TabsContent>
          {/* DEMO_END */}

          <TabsContent value="studio">
            <FactoryStudioView health={health} />
          </TabsContent>
          {/* FACTORY_ANCHOR:ui_tab_contents */}
        </Tabs>
      </main>
    </div>
  );
}
