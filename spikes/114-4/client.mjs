// Spike 114 S4: a second app-server client. Usage:
//   node client.mjs <ws://… | stdio:<command…>> <log> <actions JSON>
// actions: [["list"], ["resume", "<threadId>|latest"], ["turn", "text"], ["wait", seconds]]
import { spawn } from "node:child_process";
import { appendFileSync } from "node:fs";
const [target, log, actionsJson] = process.argv.slice(2);
const t0 = Date.now();
const note = (s) => appendFileSync(log, `${((Date.now() - t0) / 1000).toFixed(1).padStart(6)}s ${s}\n`);
let send, pending = new Map(), nextId = 1, thread = null;
function onMessage(text) {
  const msg = JSON.parse(text);
  if (msg.id != null && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); return; }
  if (msg.method) {
    const p = msg.params ?? {};
    const brief = msg.method === "item/agentMessage/delta" ? JSON.stringify(p.delta) :
      JSON.stringify({ threadId: p.threadId?.slice(0, 8), turn: p.turn?.id?.slice(0, 8), item: p.item?.type, status: p.status?.type ?? p.turn?.status }).slice(0, 160);
    note(`notify ${msg.method} ${brief}`);
    if (msg.id != null) note(`  (server request ${msg.method}, not answered)`);
  }
}
function request(method, params) {
  const id = nextId++;
  return new Promise((ok) => { pending.set(id, ok); send({ jsonrpc: "2.0", id, method, params }); });
}
if (target.startsWith("ws://")) {
  const ws = new WebSocket(target);
  await new Promise((ok, err) => { ws.onopen = ok; ws.onerror = (e) => err(new Error("ws error " + e.message)); });
  ws.onmessage = (e) => onMessage(e.data);
  send = (m) => ws.send(JSON.stringify(m));
} else {
  const [cmd, ...args] = target.slice("stdio:".length).split(" ");
  const p = spawn(cmd, args, { stdio: ["pipe", "pipe", "inherit"] });
  let buf = "";
  p.stdout.on("data", (d) => { buf += d; let i; while ((i = buf.indexOf("\n")) >= 0) { onMessage(buf.slice(0, i)); buf = buf.slice(i + 1); } });
  send = (m) => p.stdin.write(JSON.stringify(m) + "\n");
}
const init = await request("initialize", { clientInfo: { name: "spike-114-s4", version: "0" } });
note(`initialize ${init.error ? "error " + JSON.stringify(init.error) : "ok " + JSON.stringify(init.result).slice(0, 120)}`);
send({ jsonrpc: "2.0", method: "initialized" });
for (const [act, arg] of JSON.parse(actionsJson)) {
  if (act === "list") {
    const r = await request("thread/loaded/list", {});
    note(`loaded ${JSON.stringify(r.result ?? r.error).slice(0, 300)}`);
    const l = await request("thread/list", { limit: 5 });
    note(`list ${JSON.stringify((l.result?.data ?? []).map((t) => ({ id: t.id.slice(0, 8), cwd: t.cwd?.split("/").pop(), preview: t.preview?.slice(0, 30) })) ?? l.error)}`);
    thread = thread ?? r.result?.data?.[0] ?? l.result?.data?.[0]?.id;
  } else if (act === "resume") {
    const id = arg === "latest" ? thread : arg;
    const r = await request("thread/resume", { threadId: id });
    note(`resume ${id?.slice(0, 8)} ${r.error ? "error " + JSON.stringify(r.error) : "ok turns=" + (r.result?.thread?.turns?.length ?? "?")}`);
    thread = id;
  } else if (act === "turn") {
    const r = await request("turn/start", { threadId: thread, input: [{ type: "text", text: arg, text_elements: [] }] });
    note(`turn/start ${r.error ? "error " + JSON.stringify(r.error) : "ok " + r.result?.turn?.id?.slice(0, 8)}`);
  } else if (act === "wait") {
    await new Promise((ok) => setTimeout(ok, arg * 1000));
  }
}
note("done"); process.exit(0);
