import type { AppEnv, User } from "./env.ts";
import {
  clearSessionCookie,
  configuredProviders,
  deleteSession,
  getSessionUser,
} from "./auth.ts";
import { contentTypeFor, deleteAccountData, getLive, isSafeSyncPath } from "./sync.ts";
import { API_HEADERS, isSafeId, json, nowS, sameOrigin } from "./util.ts";

export async function sessionResponse(request: Request, env: AppEnv): Promise<Response> {
  const user = await getSessionUser(request, env);
  const providers = configuredProviders(env);
  if (!user) {
    return json({
      authenticated: false,
      local: false,
      scope: "cloud",
      cloud: true,
      providers,
    });
  }
  return json({
    authenticated: true,
    local: false,
    scope: "cloud",
    cloud: true,
    device: user.email || user.name,
    user: { id: user.id, email: user.email, name: user.name, avatar_url: user.avatar_url },
    providers,
    quota: { used: user.storage_used, limit: user.storage_quota },
  });
}

export async function logoutResponse(request: Request, env: AppEnv): Promise<Response> {
  if (!sameOrigin(request)) return json({ error: "cross_origin" }, 403);
  await deleteSession(request, env);
  return json({ ok: true }, 200, { "Set-Cookie": clearSessionCookie(request) });
}

export async function deleteAccount(request: Request, env: AppEnv): Promise<Response> {
  if (!sameOrigin(request)) return json({ error: "cross_origin" }, 403);
  const user = await getSessionUser(request, env);
  if (!user) return json({ error: "unauthorized" }, 401);
  await deleteAccountData(env, user);
  return json({ ok: true }, 200, { "Set-Cookie": clearSessionCookie(request) });
}

function missionSummaryList(index: { missions?: Record<string, unknown>[]; recent_incidents?: unknown[] }, url: URL) {
  const all = Array.isArray(index.missions) ? index.missions : [];
  const q = (url.searchParams.get("q") || "").trim().toLowerCase();
  const source = url.searchParams.get("source") || "";
  const days = Number(url.searchParams.get("days") || "0");
  const limit = Math.min(Math.max(1, Number(url.searchParams.get("limit") || "50") || 50), 200);
  const offset = Math.max(0, Number(url.searchParams.get("offset") || "0") || 0);
  const now = nowS();
  const since = Number.isFinite(days) && days > 0 ? now - days * 86400 : null;

  let totalDuration = 0;
  let totalDistance = 0;
  let totalIncidents = 0;
  let earliest: number | null = null;
  let filteredDuration = 0;
  let filteredDistance = 0;
  let filteredIncidents = 0;
  let filteredEarliest: number | null = null;
  const sources = new Map<string, number>();
  const matched: Record<string, unknown>[] = [];

  for (const m of all) {
    const first = Number(m.start) || 0;
    const duration = Number(m.duration_s) || 0;
    const distance = Number(m.distance_m) || 0;
    const incidents = Number(m.incidents) || 0;
    totalDuration += duration;
    totalDistance += distance;
    totalIncidents += incidents;
    earliest = earliest === null ? first : Math.min(earliest, first);
    const src = String(m.source || "");
    sources.set(src, (sources.get(src) || 0) + 1);
    if (since !== null && first < since) continue;
    if (source && src !== source) continue;
    if (q && !`${m.id ?? ""} ${m.title ?? ""} ${m.date ?? ""} ${src}`.toLowerCase().includes(q)) continue;
    filteredDuration += duration;
    filteredDistance += distance;
    filteredIncidents += incidents;
    filteredEarliest = filteredEarliest === null ? first : Math.min(filteredEarliest, first);
    matched.push(m);
  }
  const filtered = matched.length;
  const missions = matched.slice(offset, offset + limit);
  const sourceList = Array.from(sources.entries())
    .map(([name, count]) => ({ name, count }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
  const recent = Array.isArray(index.recent_incidents) ? index.recent_incidents.slice(0, 6) : [];
  return {
    missions,
    total: filtered,
    stored: all.length,
    offset,
    limit,
    totals: {
      missions: all.length,
      duration_s: totalDuration,
      distance_m: totalDistance,
      incidents: totalIncidents,
      earliest: earliest ?? 0,
    },
    filtered: {
      missions: filtered,
      duration_s: filteredDuration,
      distance_m: filteredDistance,
      incidents: filteredIncidents,
      earliest: filteredEarliest ?? 0,
    },
    sources: sourceList,
    recent_incidents: recent,
  };
}

export async function missionsList(request: Request, env: AppEnv, user: User, url: URL): Promise<Response> {
  const obj = await env.BUCKET.get(`u/${user.id}/files/index.json`);
  if (!obj) return json(missionSummaryList({ missions: [], recent_incidents: [] }, url));
  let index: { missions?: Record<string, unknown>[]; recent_incidents?: unknown[] };
  try {
    index = (await obj.json()) as typeof index;
  } catch {
    index = {};
  }
  return json(missionSummaryList(index, url));
}

export async function missionDetail(env: AppEnv, user: User, id: string): Promise<Response> {
  if (!isSafeId(id)) return json({ error: "mission_not_found" }, 404);
  const obj = await env.BUCKET.get(`u/${user.id}/files/m/${id}.json`);
  if (!obj) return json({ error: "mission_not_found" }, 404);
  if (await env.BUCKET.head("u/" + user.id + "/removed/video:" + id)) {
    const data = await obj.json<{videos?: unknown[]; files_data?: { kind?: string }[]}>();
    data.videos = [];
    data.files_data = data.files_data?.filter(file => !file.kind?.startsWith("video-"));
    return json(data);
  }
  return new Response(obj.body, {
    status: 200,
    headers: {
      ...API_HEADERS,
      "Content-Type": "application/json; charset=utf-8",
      "Content-Length": String(obj.size),
    },
  });
}

export async function mediaCatalog(env: AppEnv, user: User): Promise<Response> {
  const obj = await env.BUCKET.get(`u/${user.id}/files/media.json`);
  if (!obj) return json({ items: [], counts: { video: 0, photo: 0, sighting: 0 }, total: 0 });
  try {
    const data = await obj.json<{deleted?:string[]}>();
    delete data.deleted;
    return json(data);
  } catch {
    return json({ items: [], counts: { video: 0, photo: 0, sighting: 0 }, total: 0 });
  }
}

function fileNameFor(path: string): string {
  const m = path.match(/^api\/file\/([^/]+)\/([^/]+)$/);
  if (!m) return "archivo";
  switch (m[2]) {
    case "json":
      return `${m[1]}.json`;
    case "geojson":
      return "track.geojson";
    case "pdf":
      return "report.pdf";
    case "video-clean":
      return "clean.mp4";
    case "video-hud":
      return "hud.mp4";
    case "csv":
      return "flight.csv";
    default:
      return "archivo";
  }
}

function parseRange(header: string, size: number): { offset: number; length: number } | "invalid" | null {
  if (!header) return null;
  const m = header.match(/^bytes=(\d*)-(\d*)$/);
  if (!m) return "invalid";
  const [, startRaw, endRaw] = m;
  if (!startRaw && !endRaw) return "invalid";
  if (!startRaw) {
    const suffix = Number(endRaw);
    if (!Number.isFinite(suffix) || suffix <= 0) return "invalid";
    const length = Math.min(suffix, size);
    return { offset: size - length, length };
  }
  const start = Number(startRaw);
  if (!Number.isFinite(start) || start < 0 || start >= size) return "invalid";
  const end = endRaw ? Math.min(Number(endRaw), size - 1) : size - 1;
  if (!Number.isFinite(end) || end < start) return "invalid";
  return { offset: start, length: end - start + 1 };
}

export async function serveStoredFile(
  request: Request,
  env: AppEnv,
  user: User,
  path: string,
): Promise<Response> {
  if (!isSafeSyncPath(path)) return json({ error: "not_found" }, 404);
  const key = `u/${user.id}/files/${path}`;
  const head = await env.BUCKET.head(key);
  if (!head) return json({ error: "not_found" }, 404);
  const byPath = contentTypeFor(path);
  const contentType = byPath !== "application/octet-stream" ? byPath : (head.httpMetadata?.contentType || "application/octet-stream");
  const isMedia = contentType.startsWith("image/") || contentType.startsWith("video/");
  const disposition = isMedia ? "inline" : `attachment; filename="${fileNameFor(path)}"`;
  const headers = new Headers({
    ...API_HEADERS,
    "Content-Type": contentType,
    "Accept-Ranges": "bytes",
    "Content-Disposition": disposition,
    "Cache-Control": "private, max-age=0, must-revalidate",
  });
  if (request.method === "HEAD") {
    headers.set("Content-Length", String(head.size));
    return new Response(null, { status: 200, headers });
  }
  const rangeHeader = request.headers.get("Range");
  if (rangeHeader) {
    const range = parseRange(rangeHeader, head.size);
    if (range === "invalid") {
      headers.set("Content-Range", `bytes */${head.size}`);
      return new Response(null, { status: 416, headers });
    }
    if (range) {
      const obj = await env.BUCKET.get(key, { range: { offset: range.offset, length: range.length } });
      if (!obj) return json({ error: "not_found" }, 404);
      headers.set("Content-Range", `bytes ${range.offset}-${range.offset + range.length - 1}/${head.size}`);
      headers.set("Content-Length", String(range.length));
      return new Response(obj.body, { status: 206, headers });
    }
  }
  const obj = await env.BUCKET.get(key);
  if (!obj) return json({ error: "not_found" }, 404);
  headers.set("Content-Length", String(head.size));
  return new Response(obj.body, { status: 200, headers });
}

export async function liveForUser(env: AppEnv, user: User): Promise<Response> {
  return getLive(env, user);
}
