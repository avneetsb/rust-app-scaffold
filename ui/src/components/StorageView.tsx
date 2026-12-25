import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Download, HardDrive, RefreshCw, Trash2, Upload } from "lucide-react";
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
import { api } from "@/lib/api";
import { base64ToBytes, bytesToBase64, formatBytes } from "@/lib/encoding";

const MAX_UPLOAD_BYTES = 1024 * 1024;

/** Production Blob Storage manager backed by `app-storage` (`LocalFsBlobStore` on `blobs_data`). */
export function StorageView({
  onError,
  onNotify,
}: {
  onError: (msg: string | null) => void;
  onNotify: (msg: string) => void;
}) {
  const [keys, setKeys] = useState<string[]>([]);
  const [prefix, setPrefix] = useState("");
  const [customKey, setCustomKey] = useState("");
  const [uploading, setUploading] = useState(false);
  const [confirmDeleteKey, setConfirmDeleteKey] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const load = useCallback(async () => {
    try {
      const res = await api.listBlobs();
      setKeys(res.keys);
    } catch (err) {
      onError(err instanceof Error ? err.message : "Failed to list stored blobs");
    }
  }, [onError]);

  useEffect(() => {
    void load();
  }, [load]);

  const filteredKeys = useMemo(() => {
    const q = prefix.trim().toLowerCase();
    if (!q) return keys;
    return keys.filter((k) => k.toLowerCase().includes(q));
  }, [keys, prefix]);

  const handleUpload = async (e: React.FormEvent) => {
    e.preventDefault();
    onError(null);
    const file = fileInputRef.current?.files?.[0];
    if (!file) {
      onError("Select a file to upload (max 1 MiB).");
      return;
    }
    if (file.size > MAX_UPLOAD_BYTES) {
      onError(`File exceeds 1 MiB JSON upload limit (${formatBytes(file.size)}).`);
      return;
    }
    const key = (customKey.trim() || file.name).replace(/^\/+/, "");
    setUploading(true);
    try {
      const buf = await file.arrayBuffer();
      const b64 = bytesToBase64(new Uint8Array(buf));
      await api.uploadBlob(key, b64);
      setCustomKey("");
      if (fileInputRef.current) fileInputRef.current.value = "";
      await load();
      onNotify(`Uploaded "${key}" (${formatBytes(file.size)}).`);
    } catch (err) {
      onError(err instanceof Error ? err.message : "Upload failed");
    } finally {
      setUploading(false);
    }
  };

  const handleDownload = async (key: string) => {
    onError(null);
    try {
      const obj = await api.getBlob(key);
      if (!obj.content_base64) {
        onError(`Blob "${key}" returned empty payload.`);
        return;
      }
      const raw = base64ToBytes(obj.content_base64);
      const copy = new Uint8Array(raw.byteLength);
      copy.set(raw);
      const blob = new Blob([copy]);
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = key.split("/").pop() ?? "download.bin";
      document.body.appendChild(link);
      link.click();
      link.remove();
      URL.revokeObjectURL(url);
      onNotify(`Downloaded "${key}" (${formatBytes(obj.size_bytes)}).`);
    } catch (err) {
      onError(err instanceof Error ? err.message : "Download failed");
    }
  };

  const handleDelete = async () => {
    if (!confirmDeleteKey) return;
    const key = confirmDeleteKey;
    setConfirmDeleteKey(null);
    onError(null);
    try {
      await api.deleteBlob(key);
      await load();
      onNotify(`Deleted blob "${key}".`);
    } catch (err) {
      onError(err instanceof Error ? err.message : "Delete failed");
    }
  };

  return (
    <div className="space-y-6">
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <HardDrive className="h-5 w-5" />
            Upload File to Blob Storage
          </CardTitle>
          <CardDescription>
            Stores files safely on the persistent <code>blobs_data</code> volume (nested keys like{" "}
            <code>docs/notes.txt</code> supported, max 1 MiB).
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form onSubmit={(e) => void handleUpload(e)} className="grid gap-4 md:grid-cols-3">
            <div className="space-y-1.5">
              <Label htmlFor="blob-file">File (≤ 1 MiB)</Label>
              <Input id="blob-file" ref={fileInputRef} type="file" required />
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="blob-key">Storage Key (optional)</Label>
              <Input
                id="blob-key"
                value={customKey}
                onChange={(e) => setCustomKey(e.target.value)}
                placeholder="docs/report.pdf"
              />
            </div>
            <div className="flex items-end">
              <Button type="submit" disabled={uploading} className="w-full md:w-auto">
                <Upload className="h-4 w-4" /> {uploading ? "Uploading..." : "Upload Blob"}
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <CardTitle>Stored Blobs ({filteredKeys.length})</CardTitle>
              <CardDescription>Symlink-safe atomic storage via `api-gateway`.</CardDescription>
            </div>
            <div className="flex items-center gap-2">
              <Input
                className="max-w-xs"
                aria-label="Filter blobs by key prefix"
                placeholder="Filter by key..."
                value={prefix}
                onChange={(e) => setPrefix(e.target.value)}
              />
              <Button
                size="sm"
                variant="outline"
                aria-label="Refresh blob list"
                onClick={() => void load()}
              >
                <RefreshCw className="h-3.5 w-3.5" />
              </Button>
            </div>
          </div>
        </CardHeader>
        <CardContent>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Key</TableHead>
                <TableHead className="text-right">Actions</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {filteredKeys.map((key) => (
                <TableRow key={key}>
                  <TableCell className="font-mono text-xs">{key}</TableCell>
                  <TableCell className="space-x-1 text-right">
                    <Button
                      size="sm"
                      variant="outline"
                      aria-label={`Download blob ${key}`}
                      onClick={() => void handleDownload(key)}
                    >
                      <Download className="h-3.5 w-3.5" /> Download
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      aria-label={`Delete blob ${key}`}
                      onClick={() => setConfirmDeleteKey(key)}
                    >
                      <Trash2 className="h-4 w-4 text-destructive" />
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
              {filteredKeys.length === 0 && (
                <TableRow>
                  <TableCell colSpan={2} className="text-center text-muted-foreground">
                    No files stored yet.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      <Dialog
        open={confirmDeleteKey !== null}
        onOpenChange={(open) => !open && setConfirmDeleteKey(null)}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete stored file?</DialogTitle>
            <DialogDescription>
              This permanently removes <code>{confirmDeleteKey}</code> from blob storage.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmDeleteKey(null)}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={() => void handleDelete()}>
              Delete File
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
