"""Background worker: talks to the daemon in its own thread."""
from PySide6.QtCore import QObject, Signal, Slot

from vivw_gui.daemon_client import DaemonClient, DaemonError


class DaemonWorker(QObject):
    # Signals emitted FROM the worker thread TO the GUI thread
    reply_received = Signal(str, object)   # (cmd, data)
    request_failed = Signal(str, str)      # (cmd, error message)

    def __init__(self):
        super().__init__()
        self.client = DaemonClient(timeout_s=5.0)

    @Slot(str, object)
    def handle_request(self, cmd, args):
        """Runs in the worker thread: blocking here does NOT freeze the GUI."""
        try:
            data = self.client.request(cmd, **args)
        except DaemonError as e:
            self.request_failed.emit(cmd, str(e))
            return
        self.reply_received.emit(cmd, data)