import { describe, expect, it, vi } from "vitest";
import { base64ToBytes, bytesToBase64, encodeBlobKeyPath, formatBytes } from "./encoding";
import { requestJson } from "./api";

describe("encoding helpers", () => {
  it("encodes nested blob keys safely while removing traversal segments", () => {
    expect(encodeBlobKeyPath("docs/my report (1).pdf")).toBe("docs/my%20report%20(1).pdf");
    expect(encodeBlobKeyPath("../secret//notes.txt")).toBe("secret/notes.txt");
    expect(encodeBlobKeyPath("plain.txt")).toBe("plain.txt");
  });

  it("round-trips bytes through base64 losslessly", () => {
    const sample = new Uint8Array([0, 1, 65, 127, 128, 254, 255]);
    const encoded = bytesToBase64(sample);
    const decoded = base64ToBytes(encoded);
    expect(Array.from(decoded)).toEqual(Array.from(sample));
  });

  it("formats byte sizes cleanly", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(2048)).toBe("2.0 KB");
    expect(formatBytes(2 * 1024 * 1024)).toBe("2.0 MB");
  });
});

describe("requestJson", () => {
  it("returns parsed JSON on 200 and surfaces server message on error", async () => {
    const mockFetch = vi
      .fn()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ ok: true }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        }),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ message: "Validation failed" }), {
          status: 400,
          headers: { "Content-Type": "application/json" },
        }),
      )
      .mockResolvedValueOnce(new Response(null, { status: 204 }));

    vi.stubGlobal("fetch", mockFetch);
    try {
      await expect(requestJson<{ ok: boolean }>("/api/v1/test")).resolves.toEqual({ ok: true });
      const getCallHeaders = (mockFetch.mock.calls[0]?.[1]?.headers ?? {}) as Record<
        string,
        string
      >;
      expect(getCallHeaders["Content-Type"]).toBeUndefined();
      await expect(requestJson("/api/v1/bad")).rejects.toThrow("Validation failed");
      await expect(requestJson<void>("/api/v1/del", { method: "DELETE" })).resolves.toBeUndefined();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("dispatches app:unauthorized event on 401 outside auth endpoints", async () => {
    const mockFetch = vi.fn().mockResolvedValueOnce(
      new Response(JSON.stringify({ message: "expired" }), {
        status: 401,
        headers: { "Content-Type": "application/json" },
      }),
    );
    const events: Event[] = [];
    const handler = (e: Event) => events.push(e);
    const prevWindow = (globalThis as { window?: unknown }).window;
    const target = new EventTarget();
    (globalThis as { window?: unknown }).window = target;
    target.addEventListener("app:unauthorized", handler);
    vi.stubGlobal("fetch", mockFetch);
    try {
      await expect(requestJson("/api/v1/items")).rejects.toThrow("expired");
      expect(events).toHaveLength(1);
    } finally {
      target.removeEventListener("app:unauthorized", handler);
      (globalThis as { window?: unknown }).window = prevWindow;
      vi.unstubAllGlobals();
    }
  });
});
