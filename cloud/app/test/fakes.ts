// In-memory D1 (node:sqlite with the real migrations) and R2 so the Worker logic runs under `node --test`.
import { DatabaseSync } from "node:sqlite";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import type { AppEnv, User } from "../src/env.ts";

(globalThis as any).FixedLengthStream = class extends TransformStream<Uint8Array, Uint8Array> {
  constructor(expected: number) {
    let seen = 0;
    super({
      transform(chunk, controller) {
        seen += chunk.byteLength;
        controller.enqueue(chunk);
      },
      flush() {
        if (seen !== expected) throw new Error("length mismatch");
      },
    });
  }
};

function fakeD1() {
  const db = new DatabaseSync(":memory:");
  const dir = join(import.meta.dirname, "..", "migrations");
  for (const f of readdirSync(dir).sort()) db.exec(readFileSync(join(dir, f), "utf8"));
  const statement = (sql: string, args: unknown[] = []) => ({
    bind: (...a: unknown[]) => statement(sql, a),
    first: async () => (db.prepare(sql).get(...(args as any[])) as any) ?? null,
    all: async () => ({ results: db.prepare(sql).all(...(args as any[])) }),
    run: async () => ({ meta: { changes: Number(db.prepare(sql).run(...(args as any[])).changes) } }),
  });
  return { db, d1: { prepare: (sql: string) => statement(sql), batch: async (list: any[]) => Promise.all(list.map((s) => s.run())) } };
}

async function bytesOf(body: unknown): Promise<Uint8Array> {
  if (typeof body === "string") return new TextEncoder().encode(body);
  if (body instanceof Uint8Array) return body;
  return new Uint8Array(await new Response(body as ReadableStream).arrayBuffer());
}

function fakeR2() {
  const store = new Map<string, { bytes: Uint8Array; etag: string }>();
  let counter = 0;
  const view = (key: string) => {
    const o = store.get(key);
    if (!o) return null;
    const text = () => new TextDecoder().decode(o.bytes);
    return { key, size: o.bytes.byteLength, etag: o.etag, text: async () => text(), json: async () => JSON.parse(text()), arrayBuffer: async () => o.bytes.slice().buffer };
  };
  const bucket = {
    store,
    get: async (key: string) => view(key),
    head: async (key: string) => view(key),
    delete: async (key: string) => void store.delete(key),
    put: async (key: string, body: unknown, opts: any = {}) => {
      const prev = store.get(key);
      if (opts.onlyIf?.etagMatches && prev?.etag !== opts.onlyIf.etagMatches) return null;
      if (opts.onlyIf?.etagDoesNotMatch === "*" && prev) return null;
      store.set(key, { bytes: await bytesOf(body), etag: "e" + ++counter });
      return view(key);
    },
    createMultipartUpload: async (key: string) => bucket.resumeMultipartUpload(key, "up" + ++counter),
    resumeMultipartUpload: (key: string, uploadId: string) => {
      const parts = (bucket as any).parts ?? ((bucket as any).parts = new Map<string, Map<number, Uint8Array>>());
      const mine = parts.get(uploadId) ?? parts.set(uploadId, new Map()).get(uploadId);
      return {
        uploadId,
        uploadPart: async (partNumber: number, body: unknown) => {
          mine.set(partNumber, await bytesOf(body));
          return { partNumber, etag: `p${partNumber}` };
        },
        complete: async (list: Array<{ partNumber: number }>) => {
          const chunks = list.map((p) => mine.get(p.partNumber)!);
          const bytes = new Uint8Array(chunks.reduce((n, c) => n + c.byteLength, 0));
          chunks.reduce((at, c) => (bytes.set(c, at), at + c.byteLength), 0);
          store.set(key, { bytes, etag: "e" + ++counter });
          return view(key)!;
        },
        abort: async () => void parts.delete(uploadId),
      };
    },
  };
  return bucket;
}

export function makeEnv() {
  const { db, d1 } = fakeD1();
  const bucket = fakeR2();
  db.exec("INSERT INTO users (id, provider, provider_user_id, created_at, updated_at) VALUES ('u1','dev','d',0,0)");
  const user = db.prepare("SELECT * FROM users WHERE id='u1'").get() as unknown as User;
  return { db, bucket, user, env: { DB: d1, BUCKET: bucket } as unknown as AppEnv };
}
