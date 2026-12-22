import type { AppEnv, User } from "./env.ts";
import { callbackAuth, getSessionUser, startAuth } from "./auth.ts";
import {
  approveDevice,
  deviceAuth,
  listDevices,
  pollDevice,
  revokeDevice,
  startDevice,
  unlinkDevice,
} from "./device.ts";
import {
  deleteAccount,
  liveForUser,
  logoutResponse,
  mediaCatalog,
  missionDetail,
  missionsList,
  serveStoredFile,
  sessionResponse,
} from "./panel.ts";
import {
  abortMultipart,
  completeMultipart,
  deleteFile,
  deleteMission,
  deleteMedia,
  getManifest,
  ingestLive,
  putFile,
  putManifest,
  startMultipart,
  uploadPart,
} from "./sync.ts";
import { API_HEADERS, fail, json, rateLimit, sameOrigin, text } from "./util.ts";

async function requireUser(request: Request, env: AppEnv): Promise<User | Response> {
  const user = await getSessionUser(request, env);
  return user ?? fail(401, "unauthorized");
}

async function route(request: Request, env: AppEnv): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname;
  const method = request.method.toUpperCase();

  if ((method === "POST" || method === "PUT" || method === "DELETE" || method === "PATCH") && !sameOrigin(request)) {
    return fail(403, "cross_origin");
  }

  if (path === "/api/health" && method === "GET") return json({ ok: true, service: "cometa-cloud" });
  if (path === "/api/health" && method === "HEAD") return new Response(null, { status: 200, headers: API_HEADERS });

  if (path === "/api/session" && method === "GET") return sessionResponse(request, env);
  if (path === "/api/logout" && method === "POST") return logoutResponse(request, env);
  if (path === "/api/account" && method === "DELETE") return deleteAccount(request, env);

  if (path.startsWith("/auth/")) {
    if (method !== "GET") return fail(405, "method_not_allowed");
    const match = path.match(/^\/auth\/([a-z]+)(\/callback)?$/);
    if (!match) return fail(404, "not_found");
    const limited = await rateLimit(env, request, "auth", 60, 600);
    if (limited) return limited;
    const [, provider, callback] = match;
    return callback ? callbackAuth(provider, request, env) : startAuth(provider, request, env);
  }

  // Desktop device authorization flow (no browser session for start/poll).
  if (path === "/api/device/start" && method === "POST") {
    const limited = await rateLimit(env, request, "devstart", 30, 600);
    if (limited) return limited;
    return startDevice(request, env);
  }
  if (path === "/api/device/poll" && method === "POST") {
    const limited = await rateLimit(env, request, "devpoll", 300, 600);
    if (limited) return limited;
    return pollDevice(request, env);
  }
  if (path === "/api/device/approve" && method === "POST") return approveDevice(request, env);
  if (path === "/api/device/revoke" && method === "POST") return revokeDevice(request, env);
  if (path === "/api/devices" && method === "GET") return listDevices(request, env);
  if (path === "/api/devices" && method === "DELETE") return unlinkDevice(request, env, url.searchParams.get("id") ?? "");

  // Desktop sync and live ingest: device bearer token, never browser cookies.
  if (path.startsWith("/api/sync/") || path === "/api/ingest/live") {
    const auth = await deviceAuth(request, env);
    if (!auth) return fail(401, "unauthorized");
    const user = auth.user;
    if (path === "/api/ingest/live" && method === "POST") return ingestLive(env, user, request);
    if (path === "/api/sync/manifest") {
      if (method === "GET") return getManifest(env, user);
      if (method === "PUT" || method === "POST") return putManifest(env, user, request, auth.device.id);
      return fail(405, "method_not_allowed");
    }
    if (path === "/api/sync/file") {
      const target = url.searchParams.get("path") || "";
      if (method === "PUT" || method === "POST") return putFile(env, user, request, target);
      if (method === "DELETE") return deleteFile(env, user, target);
      return fail(405, "method_not_allowed");
    }
    if (path === "/api/sync/multipart/start" && method === "POST") return startMultipart(env, user, request);
    if (path === "/api/sync/multipart/part" && method === "PUT") return uploadPart(env, user, request, url);
    if (path === "/api/sync/multipart/complete" && method === "POST") return completeMultipart(env, user, request);
    if (path === "/api/sync/multipart/abort" && method === "POST") return abortMultipart(env, user, request);
    return fail(404, "not_found");
  }

  if (path.startsWith("/api/")) {
    const user = await requireUser(request, env);
    if (user instanceof Response) return user;
    if (path === "/api/live" && method === "GET") return liveForUser(env, user);
    if (path === "/api/missions" && method === "GET") return missionsList(request, env, user, url);
    if (path === "/api/media" && method === "DELETE") {
      const id=url.searchParams.get("id") ?? "";
      if (!id || request.headers.get("X-Cometa-Delete") !== id) return fail(400,"bad_id");
      return deleteMedia(env,user,id);
    }
    if (path === "/api/media" && method === "GET") return mediaCatalog(env, user);
    if (path.startsWith("/api/missions/")) {
      const id = path.slice("/api/missions/".length);
      if (method === "DELETE" && request.headers.get("X-Cometa-Delete") === id) return deleteMission(env,user,id);
      if (method !== "GET") return fail(405, "method_not_allowed");
      if (id.includes("/") || !id) return fail(404, "not_found");
      return missionDetail(env, user, id);
    }
    if (path.startsWith("/api/media/") || path.startsWith("/api/file/")) {
      if (method !== "GET" && method !== "HEAD") return fail(405, "method_not_allowed");
      // Request /api/... maps to stored logical path api/...
      return serveStoredFile(request, env, user, path.slice(1));
    }
    return fail(404, "not_found");
  }

  if (method !== "GET" && method !== "HEAD") return fail(405, "method_not_allowed");
  return text("No encontrado", 404);
}

export default {
  async fetch(request: Request, env: AppEnv): Promise<Response> {
    try {
      return await route(request, env);
    } catch (error) {
      console.error("unhandled_error", String(error));
      return fail(500, "server_error");
    }
  },
} satisfies ExportedHandler<AppEnv>;
