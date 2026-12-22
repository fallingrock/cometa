import { test } from "node:test";
import assert from "node:assert/strict";
import { makeEnv } from "./fakes.ts";
import { completeMultipart, putFile, putManifest, startMultipart, uploadPart } from "../src/sync.ts";

const path = "api/file/abc/video-clean";

function put(url: string, bytes: Uint8Array) {
  return new Request("https://x/" + url, { method: "PUT", body: bytes, headers: { "Content-Length": String(bytes.length) } });
}
function post(body: unknown) {
  return new Request("https://x/", { method: "POST", body: JSON.stringify(body) });
}

test("a retried part is counted once", async () => {
  const { env, user } = makeEnv();
  const start = await (await startMultipart(env, user, post({ path, size: 10 }))).json() as { uploadId: string };
  const part = (n: number, len: number) =>
    uploadPart(env, user, put("", new Uint8Array(len)), new URL(`https://x/?path=${path}&uploadId=${start.uploadId}&partNumber=${n}`));
  assert.equal((await part(1, 6)).status, 200);
  assert.equal((await part(1, 6)).status, 200, "client repeats part 1 after losing the response");
  assert.equal((await part(2, 4)).status, 200);
  const done = await completeMultipart(env, user, post({ path, uploadId: start.uploadId, size: 10, parts: [{ partNumber: 1, etag: "p1" }, { partNumber: 2, etag: "p2" }] }));
  assert.equal(done.status, 200);
});

test("putFile without Content-Length is refused, not stored empty", async () => {
  const { env, user, bucket } = makeEnv();
  const response = await putFile(env, user, new Request("https://x/", { method: "PUT", body: new Uint8Array([1, 2, 3]) }), "m/a.json");
  assert.equal(response.status, 411);
  assert.equal(bucket.store.size, 0);
});

test("a corrupt manifest.json is rebuilt by the next sync", async () => {
  const { env, user, bucket } = makeEnv();
  await bucket.put("u/u1/manifest.json", "{not json");
  const files = { "m/a.json": { sha256: "a".repeat(64), size: 3 } };
  const body = JSON.stringify({ version: 1, files });
  const response = await putManifest(env, user, new Request("https://x/", { method: "PUT", body, headers: { "Content-Length": String(body.length) } }), "dev1");
  assert.equal(response.status, 200);
  const saved = await (await bucket.get("u/u1/manifest.json"))!.json();
  assert.deepEqual(saved.files, files);
});

test("a catalog that cannot be read is not overwritten with the delta", async () => {
  const { env, user, bucket } = makeEnv();
  const kept = JSON.stringify({ version: 1, files: { "m/a.json": { sha256: "a".repeat(64), size: 3 } } });
  await bucket.put("u/u1/manifest.json", kept);
  const get = bucket.get;
  bucket.get = async (key: string) => {
    const object = await get(key);
    const broken = async (): Promise<never> => { throw new Error("stream lost"); };
    return object && { ...object, text: broken, json: broken };
  };
  const body = JSON.stringify({ version: 1, files: { "m/b.json": { sha256: "b".repeat(64), size: 3 } } });
  const request = new Request("https://x/", { method: "PUT", body, headers: { "Content-Length": String(body.length) } });
  await assert.rejects(async () => {
    const response = await putManifest(env, user, request, "dev1");
    assert.equal(response.status, 200);
  }, /stream lost/);
  assert.equal(await (await get("u/u1/manifest.json"))!.text(), kept);
});
