-- Multiple OAuth identities (Google, GitHub) can point to the same account
-- when they share a verified email address.
CREATE TABLE IF NOT EXISTS user_identities (
  provider TEXT NOT NULL,
  provider_user_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (provider, provider_user_id)
);
CREATE INDEX IF NOT EXISTS idx_user_identities_user ON user_identities(user_id);

INSERT OR IGNORE INTO user_identities (provider, provider_user_id, user_id, created_at)
SELECT provider, provider_user_id, id, created_at FROM users;
