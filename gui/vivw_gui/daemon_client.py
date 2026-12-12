"""TCP + JSON Lines client for the VIVW daemon (no Qt code here)."""
import json
import socket


class DaemonError(Exception):
    """Daemon unreachable, connection lost, or daemon replied ok=false."""


class DaemonClient:
    def __init__(self, host="127.0.0.1", port=7878, timeout_s=2.0):
        self.host, self.port, self.timeout_s = host, port, timeout_s
        self._sock = None
        self._reader = None
        self._next_id = 1

    @property
    def connected(self):
        return self._sock is not None

    def close(self):
        if self._sock:
            self._sock.close()
        self._sock = self._reader = None

    def request(self, cmd, **args):
        """Send one command, wait for its reply, return reply['data']."""
        msg = {"id": self._next_id, "cmd": cmd, "args": args}
        self._next_id += 1
        try:
            if not self.connected:
                self._sock = socket.create_connection(
                    (self.host, self.port), timeout=self.timeout_s)
                self._reader = self._sock.makefile("r", encoding="utf-8")
            self._sock.sendall((json.dumps(msg) + "\n").encode("utf-8"))
            line = self._reader.readline()
        except OSError as e:
            self.close()
            raise DaemonError(f"daemon unreachable: {e}") from e

        if not line:
            self.close()
            raise DaemonError("daemon closed the connection")

        reply = json.loads(line)
        if not reply.get("ok"):
            err = reply.get("error", {})
            raise DaemonError(f"{err.get('code')}: {err.get('message')}")
        return reply["data"]