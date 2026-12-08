#!/usr/bin/env python3
"""A stand-in for greetd, to exercise the greeter end to end.

Speaks the greetd wire protocol: 4-byte native-endian length prefix + JSON.
Logs every request it receives to stdout so a test can assert on it.

Scenarios (FAKE_SCENARIO):
  plain    - ask for the password once, accept FAKE_PASSWORD
  info     - send a PAM info message first; the greeter must acknowledge it
             (post_auth_message_response with a null response) and only then
             receive the password prompt
  visible  - ask for a visible prompt (e.g. a one-time code), which the greeter
             cannot answer; it should cancel the session and say so
  locked   - always reject the password
"""
import json
import os
import socket
import struct
import sys
import threading

SOCK = sys.argv[1] if len(sys.argv) > 1 else "/tmp/fake-greetd.sock"
PASSWORD = os.environ.get("FAKE_PASSWORD", "correct-horse")
SCENARIO = os.environ.get("FAKE_SCENARIO", "plain")

if os.path.exists(SOCK):
    os.unlink(SOCK)

server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
server.bind(SOCK)
server.listen(4)


def recv_msg(conn):
    header = conn.recv(4)
    if not header:
        return None
    (length,) = struct.unpack("<I", header)
    body = b""
    while len(body) < length:
        chunk = conn.recv(length - len(body))
        if not chunk:
            return None
        body += chunk
    return json.loads(body)


def send_msg(conn, payload):
    body = json.dumps(payload).encode()
    conn.sendall(struct.pack("<I", len(body)) + body)


def auth_message(kind, text):
    return {"type": "auth_message", "auth_message_type": kind, "auth_message": text}


FINE = {"type": "success"}
FAIL = {"type": "error", "error_type": "auth_error", "description": "invalid password"}


def handle(conn):
    # "start" -> "ack" (an info message was sent, waiting for its ack) -> "password"
    state = "start"

    while True:
        msg = recv_msg(conn)
        if msg is None:
            return
        print(json.dumps(msg), flush=True)
        kind = msg.get("type")

        if kind == "create_session":
            if SCENARIO == "visible":
                send_msg(conn, auth_message("visible", "One-time code:"))
                state = "visible"
            elif SCENARIO == "info":
                send_msg(conn, auth_message("info", "Last login: yesterday"))
                state = "ack"
            else:
                send_msg(conn, auth_message("secret", "Password:"))
                state = "password"

        elif kind == "post_auth_message_response":
            if state == "ack":
                # The reply to an info message carries no value; the real
                # prompt follows it.
                if msg.get("response") is not None:
                    print("# unexpected payload on an info ack", flush=True)
                send_msg(conn, auth_message("secret", "Password:"))
                state = "password"
            elif state == "password":
                ok = msg.get("response") == PASSWORD and SCENARIO != "locked"
                send_msg(conn, FINE if ok else FAIL)
                if not ok:
                    state = "start"
            else:
                send_msg(conn, FAIL)

        elif kind == "start_session":
            send_msg(conn, FINE)
            return

        elif kind == "cancel_session":
            send_msg(conn, FINE)
            state = "start"

        else:
            send_msg(conn, FINE)


print(f"fake greetd on {SOCK} (scenario={SCENARIO}, password={PASSWORD})", flush=True)
while True:
    conn, _ = server.accept()
    threading.Thread(target=handle, args=(conn,), daemon=True).start()
