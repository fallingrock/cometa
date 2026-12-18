import type { AppEnv } from "./env.ts";

export const USER_QUOTA_BYTES = 1024 * 1024 * 1024; // 1 GiB per account
export const GLOBAL_QUOTA_BYTES = 10_200_000_000; // leave headroom inside R2's 10 GB free tier
export const MAX_SINGLE_UPLOAD = 90 * 1024 * 1024;
export const MAX_FILE_BYTES = 1024 * 1024 * 1024;
export const SESSION_DAYS = 30;

export const API_HEADERS: Record<string, string> = {
  "Content-Type": "application/json; charset=utf-8",
  "Cache-Control": "no-store",
  "X-Content-Type-Options": "nosniff",
  "X-Frame-Options": "DENY",
  "Referrer-Policy": "no-referrer",
};

export function nowS(): number {
  return Math.floor(Date.now() / 1000);
}

export function json(
  data: unknown,
  status = 200,
  extra: Record<string, string> = {},
): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { ...API_HEADERS, ...extra },
  });
}

export function fail(status: number, error: string, extra: Record<string, string> = {}): Response {
  return json({ error }, status, extra);
}

export function text(body: string, status = 200, contentType = "text/plain; charset=utf-8"): Response {
  return new Response(body, {
    status,
    headers: { "Content-Type": contentType, "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" },
  });
}

export function redirect(location: string, extra: Record<string, string> = {}): Response {
  return new Response(null, {
    status: 302,
    headers: { Location: location, "Cache-Control": "no-store", ...extra },
  });
}

export function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]!));
}

export function toHex(bytes: Uint8Array): string {
  let out = "";
  for (const b of bytes) out += b.toString(16).padStart(2, "0");
  return out;
}

export function randomHex(bytes = 32): string {
  const buf = new Uint8Array(bytes);
  crypto.getRandomValues(buf);
  return toHex(buf);
}

export async function sha256Hex(value: string | ArrayBuffer | Uint8Array): Promise<string> {
  const data = typeof value === "string" ? new TextEncoder().encode(value) : value;
  const digest = await crypto.subtle.digest("SHA-256", data);
  return toHex(new Uint8Array(digest));
}

export function constantTimeEqual(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

export function parseCookies(request: Request): Record<string, string> {
  const out: Record<string, string> = {};
  const header = request.headers.get("Cookie") || "";
  for (const part of header.split(";")) {
    const idx = part.indexOf("=");
    if (idx < 1) continue;
    const name = part.slice(0, idx).trim();
    const value = part.slice(idx + 1).trim();
    if (name && !(name in out)) out[name] = value;
  }
  return out;
}

export function cookie(
  name: string,
  value: string,
  options: { maxAge?: number; secure?: boolean; sameSite?: "Lax" | "Strict"; path?: string } = {},
): string {
  const parts = [`${name}=${value}`, `Path=${options.path ?? "/"}`, `HttpOnly`, `SameSite=${options.sameSite ?? "Lax"}`];
  if (options.maxAge !== undefined) parts.push(`Max-Age=${options.maxAge}`);
  if (options.secure) parts.push("Secure");
  return parts.join("; ");
}

export function isHttps(request: Request): boolean {
  return new URL(request.url).protocol === "https:";
}

export function safeNext(value: string | null): string {
  if (!value) return "/";
  // Only same-origin absolute paths.
  if (!value.startsWith("/") || value.startsWith("//") || value.startsWith("/\\") || value.length > 512) return "/";
  // Browsers strip tab/CR/LF inside URLs ("/\t/evil.com" would become "//evil.com"), so reject all control chars.
  if (/[\u0000-\u001f\u007f]/.test(value)) return "/";
  return value;
}

/** Same-origin check for state-changing browser requests (CSRF guard). */
export function sameOrigin(request: Request): boolean {
  const origin = request.headers.get("Origin");
  if (!origin) return true; // non-browser clients (desktop app) have no Origin
  try {
    return origin === new URL(request.url).origin;
  } catch {
    return false;
  }
}

function b64url(bytes: Uint8Array): string {
  let str = "";
  for (const b of bytes) str += String.fromCharCode(b);
  return btoa(str).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function unb64url(value: string): Uint8Array | null {
  try {
    const pad = value.length % 4 === 0 ? "" : "=".repeat(4 - (value.length % 4));
    const raw = atob(value.replace(/-/g, "+").replace(/_/g, "/") + pad);
    const out = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
    return out;
  } catch {
    return null;
  }
}

async function hmacKey(secret: string): Promise<CryptoKey> {
  return crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret || "missing-secret"),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign", "verify"],
  );
}

export async function signPayload(secret: string, payload: unknown): Promise<string> {
  const body = b64url(new TextEncoder().encode(JSON.stringify(payload)));
  const sig = await crypto.subtle.sign("HMAC", await hmacKey(secret), new TextEncoder().encode(body));
  return `${body}.${b64url(new Uint8Array(sig))}`;
}

export async function verifyPayload<T>(secret: string, token: string): Promise<T | null> {
  const idx = token.lastIndexOf(".");
  if (idx <= 0) return null;
  const body = token.slice(0, idx);
  const sig = unb64url(token.slice(idx + 1));
  if (!sig) return null;
  try {
    const ok = await crypto.subtle.verify("HMAC", await hmacKey(secret), sig, new TextEncoder().encode(body));
    if (!ok) return null;
    const raw = unb64url(body);
    if (!raw) return null;
    return JSON.parse(new TextDecoder().decode(raw)) as T;
  } catch {
    return null;
  }
}

export function isSafeId(id: string): boolean {
  return /^[A-Za-z0-9_-]{1,160}$/.test(id);
}

/** Fixed-window per-IP limiter stored in D1 (IP hashed, counters expire naturally). */
export async function rateLimit(
  env: AppEnv,
  request: Request,
  bucket: string,
  limit: number,
  windowSeconds: number,
): Promise<Response | null> {
  const ip = request.headers.get("CF-Connecting-IP") || "local";
  const key = `${bucket}:${(await sha256Hex(ip)).slice(0, 24)}`;
  const now = nowS();
  const windowStart = now - (now % windowSeconds);
  if (Math.random() < 0.02) {
    await env.DB.prepare("DELETE FROM rate_limits WHERE window_start < ?").bind(now - 86400).run();
  }
  await env.DB.prepare(
    `INSERT INTO rate_limits (key, window_start, count) VALUES (?, ?, 1)
     ON CONFLICT(key) DO UPDATE SET
       count = CASE WHEN window_start = excluded.window_start THEN count + 1 ELSE 1 END,
       window_start = excluded.window_start`,
  )
    .bind(key, windowStart)
    .run();
  const row = await env.DB.prepare("SELECT count FROM rate_limits WHERE key = ?")
    .bind(key)
    .first<{ count: number }>();
  if ((row?.count ?? 0) > limit) {
    return json({ error: "rate_limited" }, 429, { "Retry-After": String(Math.max(1, windowStart + windowSeconds - now)) });
  }
  return null;
}
