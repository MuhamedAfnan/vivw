"""Minimal client to test the VIVW daemon over TCP + JSON Lines."""
import json
import socket

HOST, PORT = "127.0.0.1", 7878


def send(sock, reader, message: dict) -> dict:
    line = json.dumps(message) + "\n"      # one JSON object per line
    sock.sendall(line.encode("utf-8"))
    reply = reader.readline()              # read up to the next '\n'
    return json.loads(reply)


with socket.create_connection((HOST, PORT), timeout=3) as sock:
    reader = sock.makefile("r", encoding="utf-8")

    requests = [
        {"id": 1, "cmd": "ping", "args": {}},
        {"id": 2, "cmd": "get_status", "args": {}},
        {"id": 3, "cmd": "self_destruct", "args": {}},  # deliberately unknown
    ]
    for req in requests:
        print(">>", req)
        print("<<", send(sock, reader, req))
        print()

    # Deliberately broken input: the daemon must answer, not crash
    sock.sendall(b"this is not json\n")
    print(">> this is not json")
    print("<<", json.loads(reader.readline()))