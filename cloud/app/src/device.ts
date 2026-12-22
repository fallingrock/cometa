import type { AppEnv, User } from "./env.ts";
import { getSessionUser } from "./auth.ts";
import { json, nowS, randomHex, sha256Hex } from "./util.ts";

const USER_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const FLOW_TTL_S = 600;
const DEVICE_TTL_S = 365 * 86400;

export interface DeviceAuth {
  user: User;
  device: { id: string; name: string; user_id: string };
}

function normalizeUserCode(raw: string): string {
  const clean = raw.toUpperCase().replace(/[^A-Z0-9]/g, "");
  if (clean.length !== 8) return "";
  return `${clean.slice(0, 4)}-${clean.slice(4)}`;
}

function newUserCode(): string {
  const values = new Uint8Array(8);
  crypto.getRandomValues(values);
  let out = "";
  for (let i = 0; i < 8; i++) out += USER_ALPHABET[values[i] % USER_ALPHABET.length];
  return `${out.slice(0, 4)}-${out.slice(4)}`;
}

function sanitizeName(raw: unknown): string {
  const s = typeof raw === "string" ? raw : "";
  const clean = s.replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, 64);
  return clean || "Cometa escritorio";
}

export async function startDevice(request: Request, env: AppEnv): Promise<Response> {
  let body: { name?: string } = {};
  try {
    body = (await request.json()) as { name?: string };
  } catch {
    body = {};
  }
  const name = sanitizeName(body.name);
  const deviceCode = randomHex(32);
  const codeHash = await sha256Hex(deviceCode);
  const now = nowS();
  await env.DB.prepare("DELETE FROM device_flows WHERE expires_at < ?").bind(now - 3600).run();
  let userCode = "";
  for (let attempt = 0; attempt < 5; attempt++) {
    userCode = newUserCode();
    const exists = await env.DB.prepare("SELECT 1 AS x FROM device_flows WHERE user_code = ?").bind(userCode).first();
    if (!exists) break;
    userCode = "";
  }
  if (!userCode) return json({ error: "busy" }, 503);
  await env.DB.prepare(
    `INSERT INTO device_flows (device_code_hash, user_code, name, status, created_at, expires_at)
     VALUES (?, ?, ?, 'pending', ?, ?)`,
  )
    .bind(codeHash, userCode, name, now, now + FLOW_TTL_S)
    .run();
  const origin = new URL(request.url).origin;
  return json({
    device_code: deviceCode,
    user_code: userCode,
    verification_uri: `${origin}/device.html?code=${encodeURIComponent(userCode)}`,
    interval: 5,
    expires_in: FLOW_TTL_S,
  });
}

export async function pollDevice(request: Request, env: AppEnv): Promise<Response> {
  let body: { device_code?: string } = {};
  try {
    body = (await request.json()) as { device_code?: string };
  } catch {
    return json({ error: "bad_request" }, 400);
  }
  const deviceCode = typeof body.device_code === "string" ? body.device_code : "";
  if (!deviceCode || deviceCode.length > 256) return json({ error: "bad_request" }, 400);
  const hash = await sha256Hex(deviceCode);
  const flow = await env.DB.prepare("SELECT * FROM device_flows WHERE device_code_hash = ?")
    .bind(hash)
    .first<{
      device_code_hash: string;
      user_code: string;
      name: string;
      status: string;
      user_id: string | null;
      expires_at: number;
    }>();
  const now = nowS();
  if (!flow) return json({ status: "expired" });
  if (flow.expires_at <= now) {
    await env.DB.prepare("DELETE FROM device_flows WHERE device_code_hash = ?").bind(hash).run();
    return json({ status: "expired" });
  }
  if (flow.status === "pending") return json({ status: "pending" });
  if (flow.status === "denied") {
    await env.DB.prepare("DELETE FROM device_flows WHERE device_code_hash = ?").bind(hash).run();
    return json({ status: "denied" });
  }
  if (flow.status !== "approved" || !flow.user_id) return json({ status: "pending" });
  // Claim the approved flow atomically so only one poll can mint the device token.
  const claim = await env.DB.prepare(
    "UPDATE device_flows SET status = 'consuming' WHERE device_code_hash = ? AND status = 'approved'",
  )
    .bind(hash)
    .run();
  if (!claim.meta.changes) return json({ status: "pending" });
  const user = await env.DB.prepare("SELECT * FROM users WHERE id = ?").bind(flow.user_id).first<User>();
  if (!user) {
    await env.DB.prepare("DELETE FROM device_flows WHERE device_code_hash = ?").bind(hash).run();
    return json({ status: "denied" });
  }
  const token = randomHex(32);
  const tokenHash = await sha256Hex(token);
  const deviceId = randomHex(12);
  await env.DB.batch([
    env.DB.prepare(
      `INSERT INTO devices (id, user_id, name, token_hash, created_at, last_seen, expires_at)
       VALUES (?, ?, ?, ?, ?, ?, ?)`,
    ).bind(deviceId, user.id, flow.name, tokenHash, now, now, now + DEVICE_TTL_S),
    env.DB.prepare("DELETE FROM device_flows WHERE device_code_hash = ?").bind(hash),
  ]);
  return json({
    status: "approved",
    token,
    api_base: new URL(request.url).origin,
    user: { id: user.id, email: user.email, name: user.name },
    device: { id: deviceId, name: flow.name },
  });
}

export async function approveDevice(request: Request, env: AppEnv): Promise<Response> {
  const user = await getSessionUser(request, env);
  if (!user) return json({ error: "unauthorized" }, 401);
  let body: { code?: string; action?: string } = {};
  try {
    body = (await request.json()) as { code?: string; action?: string };
  } catch {
    return json({ error: "bad_request" }, 400);
  }
  const code = normalizeUserCode(typeof body.code === "string" ? body.code : "");
  if (!code) return json({ error: "invalid_code" }, 400);
  const flow = await env.DB.prepare("SELECT * FROM device_flows WHERE user_code = ?")
    .bind(code)
    .first<{ device_code_hash: string; name: string; status: string; expires_at: number }>();
  const now = nowS();
  if (!flow || flow.expires_at <= now) return json({ error: "expired_code" }, 410);
  if (flow.status !== "pending") return json({ error: "already_used" }, 409);
  if (body.action === "deny") {
    await env.DB.prepare("UPDATE device_flows SET status = 'denied', user_id = ? WHERE user_code = ?")
      .bind(user.id, code)
      .run();
    return json({ ok: true, approved: false });
  }
  const updated = await env.DB.prepare(
    "UPDATE device_flows SET status = 'approved', user_id = ? WHERE user_code = ? AND status = 'pending'",
  )
    .bind(user.id, code)
    .run();
  if (!updated.meta.changes) return json({ error: "already_used" }, 409);
  return json({ ok: true, approved: true, device: { name: flow.name } });
}

export async function deviceAuth(request: Request, env: AppEnv): Promise<DeviceAuth | null> {
  const header = request.headers.get("Authorization") || "";
  const token = header.startsWith("Bearer ") ? header.slice(7).trim() : "";
  if (!token || token.length > 256) return null;
  const hash = await sha256Hex(token);
  const now = nowS();
  const row = await env.DB.prepare(
    `SELECT d.id AS device_id, d.name AS device_name, d.user_id AS device_user,
            d.last_seen AS device_seen, d.expires_at AS device_expires, u.*
     FROM devices d JOIN users u ON u.id = d.user_id
     WHERE d.token_hash = ? AND d.expires_at > ?`,
  )
    .bind(hash, now)
    .first<User & { device_id: string; device_name: string; device_user: string; device_seen: number; device_expires: number }>();
  if (!row) return null;
  if (now - row.device_seen > 60) {
    await env.DB.prepare("UPDATE devices SET last_seen = ? WHERE id = ?").bind(now, row.device_id).run();
  }
  return {
    user: row,
    device: { id: row.device_id, name: row.device_name, user_id: row.device_user },
  };
}

export async function revokeDevice(request: Request, env: AppEnv): Promise<Response> {
  const auth = await deviceAuth(request, env);
  if (!auth) return json({ error: "unauthorized" }, 401);
  await env.DB.prepare("DELETE FROM devices WHERE id = ?").bind(auth.device.id).run();
  return json({ ok: true });
}

/** The owner unlinks one of their devices from the browser (a lost or sold computer). */
export async function unlinkDevice(request: Request, env: AppEnv, id: string): Promise<Response> {
  const user = await getSessionUser(request, env);
  if (!user) return json({ error: "unauthorized" }, 401);
  if (!id || request.headers.get("X-Cometa-Delete") !== id) return json({ error: "bad_id" }, 400);
  const gone = await env.DB.prepare("DELETE FROM devices WHERE id = ? AND user_id = ?").bind(id, user.id).run();
  return gone.meta.changes ? json({ ok: true }) : json({ error: "not_found" }, 404);
}

export async function listDevices(request: Request, env: AppEnv): Promise<Response> {
  const user = await getSessionUser(request, env);
  if (!user) return json({ error: "unauthorized" }, 401);
  const rows = await env.DB.prepare(
    "SELECT id, name, created_at, last_seen, expires_at FROM devices WHERE user_id = ? ORDER BY last_seen DESC",
  )
    .bind(user.id)
    .all();
  const manifest = await env.BUCKET.get("u/" + user.id + "/manifest.json");
  const synced = (await manifest?.json<{synced?:Record<string,number>}>())?.synced ?? {};
  return json({ devices: (rows.results ?? []).map(row => ({...row,last_sync:synced[String(row.id)] ?? null})) });
}
