import type { AppEnv, User } from "./env.ts";
import {
  API_HEADERS,
  SESSION_DAYS,
  cookie,
  isHttps,
  json,
  nowS,
  parseCookies,
  randomHex,
  redirect,
  safeNext,
  sha256Hex,
  signPayload,
  verifyPayload,
} from "./util.ts";

const SESSION_COOKIE = "cometa_session";
const STATE_COOKIE = "cometa_oauth_state";

export type ProviderId = "github" | "google" | "dev";

export interface OAuthProfile {
  provider: ProviderId;
  providerId: string;
  email: string;
  emailVerified: boolean;
  name: string;
  avatarUrl: string;
}

export function configuredProviders(env: AppEnv): ProviderId[] {
  const list: ProviderId[] = [];
  if (env.GITHUB_CLIENT_ID && env.GITHUB_CLIENT_SECRET) list.push("github");
  if (env.GOOGLE_CLIENT_ID && env.GOOGLE_CLIENT_SECRET) list.push("google");
  // Local development shortcut only: never configure DEV_LOGIN_EMAIL in production.
  if (env.DEV_LOGIN_EMAIL) list.push("dev");
  return list;
}

export async function getSessionUser(request: Request, env: AppEnv): Promise<User | null> {
  const token = parseCookies(request)[SESSION_COOKIE];
  if (!token) return null;
  const hash = await sha256Hex(token);
  const now = nowS();
  const user = await env.DB.prepare(
    `SELECT u.* FROM sessions s JOIN users u ON u.id = s.user_id
     WHERE s.token_hash = ? AND s.expires_at > ?`,
  )
    .bind(hash, now)
    .first<User>();
  return user ?? null;
}

export async function createSession(env: AppEnv, userId: string, request: Request): Promise<string> {
  const token = randomHex(32);
  const hash = await sha256Hex(token);
  const now = nowS();
  const expires = now + SESSION_DAYS * 86400;
  await env.DB.prepare(
    "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)",
  )
    .bind(hash, userId, now, expires)
    .run();
  // Opportunistic cleanup so the table does not grow forever.
  await env.DB.prepare("DELETE FROM sessions WHERE expires_at <= ?").bind(now).run();
  return cookie(SESSION_COOKIE, token, {
    maxAge: SESSION_DAYS * 86400,
    secure: isHttps(request),
    sameSite: "Lax",
  });
}

export function clearSessionCookie(request: Request): string {
  return cookie(SESSION_COOKIE, "", { maxAge: 0, secure: isHttps(request), sameSite: "Lax" });
}

export async function deleteSession(request: Request, env: AppEnv): Promise<void> {
  const token = parseCookies(request)[SESSION_COOKIE];
  if (!token) return;
  const hash = await sha256Hex(token);
  await env.DB.prepare("DELETE FROM sessions WHERE token_hash = ?").bind(hash).run();
}

export async function upsertUser(env: AppEnv, profile: OAuthProfile): Promise<User> {
  const now = nowS();
  const email = profile.email.trim();
  const name = profile.name.trim().slice(0, 120);
  const avatarUrl = profile.avatarUrl.slice(0, 500);
  const identity = await env.DB.prepare(
    `SELECT u.* FROM user_identities i JOIN users u ON u.id = i.user_id
     WHERE i.provider = ? AND i.provider_user_id = ?`,
  )
    .bind(profile.provider, profile.providerId)
    .first<User>();
  let user = identity;
  if (!user && profile.emailVerified && email) {
    user = await env.DB.prepare("SELECT * FROM users WHERE lower(email) = lower(?) ORDER BY created_at ASC LIMIT 1")
      .bind(email)
      .first<User>();
  }
  let userId: string;
  if (!user) {
    userId = randomHex(16);
    await env.DB.batch([
      env.DB.prepare(
        `INSERT INTO users (id, provider, provider_user_id, email, name, avatar_url, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
      ).bind(userId, profile.provider, profile.providerId, email, name, avatarUrl, now, now),
      env.DB.prepare(
        "INSERT OR IGNORE INTO user_identities (provider, provider_user_id, user_id, created_at) VALUES (?, ?, ?, ?)",
      ).bind(profile.provider, profile.providerId, userId, now),
    ]);
  } else {
    userId = user.id;
    await env.DB.batch([
      env.DB.prepare(
        `UPDATE users SET
           name = ?,
           avatar_url = ?,
           email = CASE WHEN ? = 1 OR email = '' THEN ? ELSE email END,
           updated_at = ?
         WHERE id = ?`,
      ).bind(name, avatarUrl, profile.emailVerified ? 1 : 0, email, now, userId),
      env.DB.prepare(
        "INSERT OR IGNORE INTO user_identities (provider, provider_user_id, user_id, created_at) VALUES (?, ?, ?, ?)",
      ).bind(profile.provider, profile.providerId, userId, now),
    ]);
  }
  const fresh = await env.DB.prepare("SELECT * FROM users WHERE id = ?").bind(userId).first<User>();
  if (!fresh) throw new Error("user_upsert_failed");
  return fresh;
}

function callbackUrl(request: Request, provider: string): string {
  return `${new URL(request.url).origin}/auth/${provider}/callback`;
}

export async function startAuth(provider: string, request: Request, env: AppEnv): Promise<Response> {
  const url = new URL(request.url);
  const next = safeNext(url.searchParams.get("next"));
  const out = new URL(request.url);
  if (provider === "dev") {
    if (!env.DEV_LOGIN_EMAIL) return json({ error: "provider_not_configured" }, 404);
    const user = await upsertUser(env, {
      provider: "dev",
      providerId: "local",
      email: env.DEV_LOGIN_EMAIL,
      emailVerified: true,
      name: "Dev local",
      avatarUrl: "",
    });
    const sessionCookie = await createSession(env, user.id, request);
    return redirect(next, { "Set-Cookie": sessionCookie });
  }
  if (provider !== "github" && provider !== "google") return json({ error: "unknown_provider" }, 404);
  if (!configuredProviders(env).includes(provider)) return json({ error: "provider_not_configured" }, 503);

  const state = await signPayload(env.AUTH_SECRET, { p: provider, n: randomHex(16), t: nowS(), next });
  const stateCookie = cookie(STATE_COOKIE, state, { maxAge: 600, secure: isHttps(request), sameSite: "Lax" });
  out.search = "";
  let target: string;
  if (provider === "github") {
    const q = new URLSearchParams({
      client_id: env.GITHUB_CLIENT_ID,
      redirect_uri: callbackUrl(request, "github"),
      scope: "read:user user:email",
      state,
      allow_signup: "true",
    });
    target = `https://github.com/login/oauth/authorize?${q}`;
  } else {
    const q = new URLSearchParams({
      client_id: env.GOOGLE_CLIENT_ID,
      redirect_uri: callbackUrl(request, "google"),
      response_type: "code",
      scope: "openid email profile",
      state,
      prompt: "select_account",
    });
    target = `https://accounts.google.com/o/oauth2/v2/auth?${q}`;
  }
  return redirect(target, { "Set-Cookie": stateCookie });
}

async function stateFromRequest(request: Request, env: AppEnv): Promise<{ p: string; next: string } | null> {
  const url = new URL(request.url);
  const supplied = url.searchParams.get("state") || "";
  const stored = parseCookies(request)[STATE_COOKIE] || "";
  if (!supplied || !stored || supplied !== stored) return null;
  const payload = await verifyPayload<{ p: string; n: string; t: number; next: string }>(env.AUTH_SECRET, stored);
  if (!payload) return null;
  if (nowS() - payload.t > 600) return null;
  return { p: payload.p, next: safeNext(payload.next) };
}

function clearStateCookie(request: Request): string {
  return cookie(STATE_COOKIE, "", { maxAge: 0, secure: isHttps(request), sameSite: "Lax" });
}

async function githubProfile(
  env: AppEnv,
  code: string,
  redirectUri: string,
): Promise<OAuthProfile> {
  const tokenRes = await fetch("https://github.com/login/oauth/access_token", {
    method: "POST",
    headers: { Accept: "application/json", "Content-Type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      client_id: env.GITHUB_CLIENT_ID,
      client_secret: env.GITHUB_CLIENT_SECRET,
      code,
      redirect_uri: redirectUri,
    }),
  });
  if (!tokenRes.ok) throw new Error("github_token_failed");
  const token = (await tokenRes.json()) as { access_token?: string };
  if (!token.access_token) throw new Error("github_token_missing");
  const headers = {
    Authorization: `Bearer ${token.access_token}`,
    Accept: "application/vnd.github+json",
    "User-Agent": "cometa-cloud",
    "X-GitHub-Api-Version": "2022-11-28",
  };
  const userRes = await fetch("https://api.github.com/user", { headers });
  if (!userRes.ok) throw new Error("github_user_failed");
  const gh = (await userRes.json()) as {
    id?: number;
    login?: string;
    name?: string | null;
    email?: string | null;
    avatar_url?: string | null;
  };
  if (!gh.id) throw new Error("github_profile_invalid");
  let email = "";
  let emailVerified = false;
  const emailsRes = await fetch("https://api.github.com/user/emails", { headers });
  if (emailsRes.ok) {
    const emails = (await emailsRes.json()) as Array<{ email?: string; primary?: boolean; verified?: boolean }>;
    const verified = emails.find((e) => e.primary && e.verified) || emails.find((e) => e.verified);
    if (verified?.email) {
      email = verified.email;
      emailVerified = true;
    }
  }
  if (!email) email = gh.email || `${gh.login || gh.id}@users.noreply.github.com`;
  return {
    provider: "github",
    providerId: String(gh.id),
    email,
    emailVerified,
    name: gh.name || gh.login || email,
    avatarUrl: gh.avatar_url || "",
  };
}

async function googleProfile(
  env: AppEnv,
  code: string,
  redirectUri: string,
): Promise<OAuthProfile> {
  const tokenRes = await fetch("https://oauth2.googleapis.com/token", {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      client_id: env.GOOGLE_CLIENT_ID,
      client_secret: env.GOOGLE_CLIENT_SECRET,
      code,
      grant_type: "authorization_code",
      redirect_uri: redirectUri,
    }),
  });
  if (!tokenRes.ok) throw new Error("google_token_failed");
  const token = (await tokenRes.json()) as { access_token?: string };
  if (!token.access_token) throw new Error("google_token_missing");
  const infoRes = await fetch("https://openidconnect.googleapis.com/v1/userinfo", {
    headers: { Authorization: `Bearer ${token.access_token}` },
  });
  if (!infoRes.ok) throw new Error("google_user_failed");
  const g = (await infoRes.json()) as {
    sub?: string;
    email?: string;
    email_verified?: boolean;
    name?: string;
    picture?: string;
  };
  if (!g.sub || !g.email) throw new Error("google_profile_invalid");
  return {
    provider: "google",
    providerId: g.sub,
    email: g.email,
    emailVerified: g.email_verified === true,
    name: g.name || g.email,
    avatarUrl: g.picture || "",
  };
}

export async function callbackAuth(provider: string, request: Request, env: AppEnv): Promise<Response> {
  const state = await stateFromRequest(request, env);
  if (!state || state.p !== provider) return json({ error: "invalid_state" }, 400, { "Set-Cookie": clearStateCookie(request) });
  const url = new URL(request.url);
  const code = url.searchParams.get("code") || "";
  if (!code) return json({ error: "missing_code" }, 400, { "Set-Cookie": clearStateCookie(request) });
  try {
    let profile: OAuthProfile;
    if (provider === "github") profile = await githubProfile(env, code, callbackUrl(request, provider));
    else if (provider === "google") profile = await googleProfile(env, code, callbackUrl(request, provider));
    else return json({ error: "unknown_provider" }, 404);
    const user = await upsertUser(env, profile);
    const sessionCookie = await createSession(env, user.id, request);
    const headers = new Headers({ Location: state.next, "Cache-Control": "no-store" });
    const current = new Headers({ "Set-Cookie": clearStateCookie(request) });
    headers.append("Set-Cookie", sessionCookie);
    headers.append("Set-Cookie", current.get("Set-Cookie")!);
    return new Response(null, { status: 302, headers });
  } catch (e) {
    console.error("oauth_callback_failed", provider, String(e));
    return json({ error: "oauth_failed" }, 502, { "Set-Cookie": clearStateCookie(request) });
  }
}
