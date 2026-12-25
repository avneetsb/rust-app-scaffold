import { useCallback, useEffect, useMemo, useState } from "react";
import {
  ChevronLeft,
  ChevronRight,
  Download,
  History,
  Pencil,
  Plus,
  RotateCcw,
  Trash2,
} from "lucide-react";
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
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { api, type AuditEntryDto, type ItemDto, type TrashRecordDto } from "@/lib/api";

const PER_PAGE = 20;

export function ItemsView({
  onTotalChange,
  onError,
  onNotify,
  reloadToken,
}: {
  onTotalChange: (total: number) => void;
  onError: (msg: string | null) => void;
  onNotify: (msg: string) => void;
  reloadToken: number;
}) {
  const [page, setPage] = useState(1);
  const [items, setItems] = useState<ItemDto[]>([]);
  const [totalItems, setTotalItems] = useState(0);
  const [auditLogs, setAuditLogs] = useState<AuditEntryDto[]>([]);
  const [trashRecords, setTrashRecords] = useState<TrashRecordDto[]>([]);
  const [itemName, setItemName] = useState("");
  const [itemDesc, setItemDesc] = useState("");
  const [search, setSearch] = useState("");
  const [editing, setEditing] = useState<ItemDto | null>(null);
  const [editName, setEditName] = useState("");
  const [editDesc, setEditDesc] = useState("");
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    const [listRes, auditRes, trashRes] = await Promise.allSettled([
      api.listItems(page, PER_PAGE),
      api.listAudit(25),
      api.listTrash(25),
    ]);
    if (listRes.status === "fulfilled") {
      setItems(listRes.value.items);
      setTotalItems(listRes.value.total);
      onTotalChange(listRes.value.total);
    } else {
      onError(listRes.reason instanceof Error ? listRes.reason.message : "Failed to load items");
    }
    if (auditRes.status === "fulfilled") setAuditLogs(auditRes.value);
    if (trashRes.status === "fulfilled") setTrashRecords(trashRes.value);
  }, [page, onTotalChange, onError]);

  useEffect(() => {
    void load();
  }, [load, reloadToken]);

  const totalPages = Math.max(1, Math.ceil(totalItems / PER_PAGE));

  const filteredItems = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (i) => i.name.toLowerCase().includes(q) || i.description.toLowerCase().includes(q),
    );
  }, [items, search]);

  const handleCreateItem = async (e: React.FormEvent) => {
    e.preventDefault();
    onError(null);
    setSaving(true);
    try {
      await api.createItem({ name: itemName, description: itemDesc });
      setItemName("");
      setItemDesc("");
      setPage(1);
      await load();
      onNotify("Item created.");
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to create item");
    } finally {
      setSaving(false);
    }
  };

  const openEdit = (item: ItemDto) => {
    setEditing(item);
    setEditName(item.name);
    setEditDesc(item.description);
  };

  const handleSaveEdit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editing) return;
    onError(null);
    setSaving(true);
    try {
      await api.updateItem(editing.id, { name: editName, description: editDesc });
      setEditing(null);
      await load();
      onNotify("Item updated.");
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to update item");
    } finally {
      setSaving(false);
    }
  };

  const handleDeleteItem = async (item: ItemDto) => {
    onError(null);
    try {
      await api.deleteItem(item.id);
      await load();
      onNotify(`Moved "${item.name}" to Trash Bin (30-day restore).`);
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to delete item");
    }
  };

  const handleExportItems = async (format: "csv" | "json" | "ndjson") => {
    onError(null);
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
      onNotify(`Exported ${exportedRows} row(s) as ${filename}`);
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to export items");
    }
  };

  const handleRestoreTrash = async (id: string) => {
    onError(null);
    try {
      await api.restoreTrash(id);
      await load();
      onNotify("Item restored from Trash Bin.");
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to restore trashed item");
    }
  };

  return (
    <div className="space-y-6">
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
              <Button type="submit" disabled={saving} className="w-full md:w-auto">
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
              <CardTitle>
                Items ({totalItems})
              </CardTitle>
              <CardDescription>
                Server-side paginated SeaORM repository + Valkey read-through cache.
              </CardDescription>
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
                aria-label="Filter items on current page"
                placeholder="Filter current page..."
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Name</TableHead>
                <TableHead>Description</TableHead>
                <TableHead>ID</TableHead>
                <TableHead className="text-right">Actions</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {filteredItems.map((item) => (
                <TableRow key={item.id}>
                  <TableCell className="font-medium">{item.name}</TableCell>
                  <TableCell className="text-muted-foreground">{item.description}</TableCell>
                  <TableCell className="font-mono text-xs">{item.id.slice(0, 8)}…</TableCell>
                  <TableCell className="space-x-1 text-right">
                    <Button
                      size="sm"
                      variant="ghost"
                      aria-label={`Edit item ${item.name}`}
                      onClick={() => openEdit(item)}
                    >
                      <Pencil className="h-4 w-4" />
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      aria-label={`Delete item ${item.name}`}
                      onClick={() => void handleDeleteItem(item)}
                    >
                      <Trash2 className="h-4 w-4 text-destructive" />
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
              {filteredItems.length === 0 && (
                <TableRow>
                  <TableCell colSpan={4} className="text-center text-muted-foreground">
                    No items on this page. Create one above.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>

          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span>
              Page {page} of {totalPages} ({PER_PAGE} per page)
            </span>
            <div className="flex gap-2">
              <Button
                size="sm"
                variant="outline"
                disabled={page <= 1}
                aria-label="Previous page"
                onClick={() => setPage((p) => Math.max(1, p - 1))}
              >
                <ChevronLeft className="h-3.5 w-3.5" /> Prev
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={page >= totalPages}
                aria-label="Next page"
                onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
              >
                Next <ChevronRight className="h-3.5 w-3.5" />
              </Button>
            </div>
          </div>
        </CardContent>
      </Card>

      <div className="grid gap-6 lg:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2 text-base">
              <Trash2 className="h-4 w-4" />
              Trash Bin ({trashRecords.filter((t) => !t.restored_at).length})
            </CardTitle>
            <CardDescription>30-day soft-delete snapshots with one-click restore.</CardDescription>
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
            <CardDescription>Immutable log of item mutations and restores.</CardDescription>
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
                    <TableCell className="text-xs text-muted-foreground">{entry.actor}</TableCell>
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

      <Dialog open={editing !== null} onOpenChange={(open) => !open && setEditing(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Edit Item</DialogTitle>
            <DialogDescription>
              Updates PostgreSQL atomically and invalidates the Valkey cache entry.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={(e) => void handleSaveEdit(e)} className="space-y-4">
            <div className="space-y-1.5">
              <Label htmlFor="edit-item-name">Name</Label>
              <Input
                id="edit-item-name"
                required
                value={editName}
                onChange={(e) => setEditName(e.target.value)}
              />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="edit-item-desc">Description</Label>
              <Input
                id="edit-item-desc"
                value={editDesc}
                onChange={(e) => setEditDesc(e.target.value)}
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setEditing(null)}>
                Cancel
              </Button>
              <Button type="submit" disabled={saving}>
                Save Changes
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}
