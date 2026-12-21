import { test } from "node:test";
import assert from "node:assert/strict";
import { makeEnv } from "./fakes.ts";
import { completeMultipart, startMultipart, uploadPart } from "../src/sync.ts";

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
