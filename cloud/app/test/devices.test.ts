import { test } from "node:test";
import assert from "node:assert/strict";
import { makeEnv } from "./fakes.ts";
import worker from "../src/index.ts";
import { sha256Hex } from "../src/util.ts";

async function setup() {
  const ctx = makeEnv();
  const { db } = ctx;
  db.exec("INSERT INTO users (id, provider, provider_user_id, created_at, updated_at) VALUES ('u2','dev','e',0,0)");
  db.prepare("INSERT INTO sessions VALUES (?, 'u1', 0, 9999999999)").run(await sha256Hex("tok"));
  const device = db.prepare("INSERT INTO devices VALUES (?, ?, 'x', ?, 0, 0, 9999999999)");
  device.run("mine", "u1", "h1");
  device.run("theirs", "u2", "h2");
  const del = (id: string, extra: Record<string, string> = { "X-Cometa-Delete": id }) =>
    worker.fetch(new Request(`https://app.test/api/devices?id=${id}`, { method: "DELETE", headers: { Cookie: "cometa_session=tok", ...extra } }), ctx.env);
  const left = () => (db.prepare("SELECT id FROM devices ORDER BY id").all() as { id: string }[]).map((r) => r.id);
  return { del, left };
}

test("the owner can unlink a lost device from the browser", async () => {
  const { del, left } = await setup();
  assert.equal((await del("mine")).status, 200);
  assert.deepEqual(left(), ["theirs"]);
});

test("another account's device and a missing header are refused", async () => {
  const { del, left } = await setup();
  assert.equal((await del("theirs")).status, 404);
  assert.equal((await del("mine", {})).status, 400);
  assert.equal((await del("mine", { Origin: "https://evil.test", "X-Cometa-Delete": "mine" })).status, 403);
  assert.deepEqual(left(), ["mine", "theirs"]);
});
