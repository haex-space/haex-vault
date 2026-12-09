"""Spike 114 S2: runs the VS Code extension's claude binary as the extension does (stream-json,
--permission-prompt-tool=stdio) and answers its permission requests itself, with timestamps."""
import json, os, subprocess, sys, threading, time
binary, workdir, settings, prompt, log = sys.argv[1:6]
env = dict(os.environ, CLAUDE_CODE_ENTRYPOINT="claude-vscode")
args = [binary, "--output-format", "stream-json", "--verbose", "--input-format", "stream-json",
        "--permission-prompt-tool=stdio", "--setting-sources=project,local", "--settings", settings,
        "--model", "haiku", "--permission-mode=default"]
t0 = time.time()
out = open(log, "a")
def note(text):
    out.write(f"{time.time() - t0:7.1f}s {text}\n"); out.flush()
p = subprocess.Popen(args, cwd=workdir, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": prompt}}) + "\n"); p.stdin.flush()
for line in p.stdout:
    msg = json.loads(line)
    kind = msg.get("type")
    if kind == "control_request":
        req = msg["request"]
        note(f"control_request {req.get('subtype')} tool={req.get('tool_name')}")
        if req.get("subtype") == "can_use_tool":
            resp = {"behavior": "allow", "updatedInput": req.get("input", {})}
        else:
            resp = {}
        answer_after = os.environ.get("ANSWER_AFTER", "0")
        if req.get("subtype") == "can_use_tool" and answer_after == "never":
            note("  (the UI does not answer)")
            continue
        def answer(rid=msg["request_id"], resp=resp, delay=float(answer_after) if req.get("subtype") == "can_use_tool" else 0):
            time.sleep(delay)
            if p.poll() is None:
                note(f"  UI answers allow after {delay}s")
                p.stdin.write(json.dumps({"type": "control_response", "response": {"subtype": "success",
                             "request_id": rid, "response": resp}}) + "\n"); p.stdin.flush()
        threading.Thread(target=answer, daemon=True).start()
    elif kind == "system" and msg.get("subtype") == "init":
        note(f"init session={msg.get('session_id')} version={msg.get('claude_code_version')}")
    elif kind == "assistant":
        for block in msg["message"]["content"]:
            if block.get("type") == "tool_use":
                note(f"tool_use {block['name']} {json.dumps(block['input'])[:80]}")
    elif kind == "user":
        for block in msg.get("message", {}).get("content", []) if isinstance(msg.get("message", {}).get("content"), list) else []:
            if block.get("type") == "tool_result":
                note(f"tool_result error={block.get('is_error', False)} {str(block.get('content'))[:120]}")
    elif kind == "control_cancel_request":
        note(f"control_cancel_request {msg.get('request_id')}")
    elif kind == "result":
        note(f"result {msg.get('subtype')} turns={msg.get('num_turns')} cost={msg.get('total_cost_usd')}")
        break
p.stdin.close(); p.terminate(); p.wait(timeout=30)
