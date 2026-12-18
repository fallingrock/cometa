export interface AppEnv {
  DB: D1Database;
  BUCKET: R2Bucket;
  AUTH_SECRET: string;
  GITHUB_CLIENT_ID: string;
  GITHUB_CLIENT_SECRET: string;
  GOOGLE_CLIENT_ID: string;
  GOOGLE_CLIENT_SECRET: string;
  DEV_LOGIN_EMAIL?: string;
}

export interface User {
  id: string;
  provider: string;
  provider_user_id: string;
  email: string;
  name: string;
  avatar_url: string;
  storage_used: number;
  storage_quota: number;
  created_at: number;
  updated_at: number;
}
