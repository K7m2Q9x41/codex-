from __future__ import annotations

import json
import math
import os
import queue
import re
import shutil
import subprocess
import threading
import time
from datetime import datetime
from pathlib import Path

from PySide6.QtCore import QLockFile, QObject, Property, QSettings, QStandardPaths, QTimer, Signal, Slot, Qt
from PySide6.QtGui import QColor, QFont, QFontMetrics, QGuiApplication, QPainter
from PySide6.QtQuick import QQuickPaintedItem, QQuickWindow
from PySide6.QtQml import QQmlApplicationEngine, qmlRegisterType


APP_NAME = "Codex Quota Ball"
POLL_SECONDS = 30


def find_codex() -> str | None:
    for name in ("codex.exe", "codex.cmd", "codex"):
        found = shutil.which(name)
        if found:
            return found
    return None


def find_automation() -> dict | None:
    home = os.environ.get("USERPROFILE") or os.environ.get("HOME") or str(Path.home())
    base = Path(home) / ".codex" / "automations"
    if not base.exists():
        return None
    for path in base.glob("*/automation.toml"):
        try:
            text = path.read_text(encoding="utf-8")
        except OSError:
            continue
        if "111" not in text or "小时" not in text:
            continue
        status = re.search(r'^status\s*=\s*"([^"]+)"', text, re.M)
        target = re.search(r'^target_thread_id\s*=\s*"([^"]+)"', text, re.M)
        return {"active": bool(status and status.group(1) == "ACTIVE"), "target": target.group(1) if target else ""}
    return None


def pick_primary(data: dict) -> dict | None:
    by_id = data.get("rateLimitsByLimitId") or {}
    codex = by_id.get("codex") if isinstance(by_id, dict) else None
    codex = codex or data.get("rateLimits")
    primary = codex.get("primary") if isinstance(codex, dict) else None
    return primary if isinstance(primary, dict) else None


def format_duration(seconds: float) -> str:
    seconds = max(0, int(seconds))
    if seconds:
        seconds = int(math.ceil(seconds / 60) * 60)
    hours, rest = divmod(seconds, 3600)
    minutes, _ = divmod(rest, 60)
    return f"{hours:02d}:{minutes:02d}"


def format_reset(timestamp: float) -> str:
    if not timestamp:
        return "--:--"
    return datetime.fromtimestamp(timestamp).strftime("%H:%M")


class CodexClient:
    def __init__(self, executable: str | None):
        self.executable = executable
        self.process: subprocess.Popen | None = None
        self.responses: queue.Queue[dict] = queue.Queue()
        self.lock = threading.Lock()
        self.request_id = 0

    def start(self) -> None:
        if self.process:
            return
        if not self.executable:
            raise RuntimeError("找不到 Codex 命令")
        self.process = subprocess.Popen(
            [self.executable, "app-server", "--stdio"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
        )
        threading.Thread(target=self._read, daemon=True).start()
        self.call("initialize", {"clientInfo": {"name": "codex-quota-ball-qt", "version": "2.0.0"}}, 12)
        self._notify("initialized", {})

    def _read(self) -> None:
        if not self.process or not self.process.stdout:
            return
        try:
            for line in self.process.stdout:
                try:
                    value = json.loads(line)
                except ValueError:
                    continue
                if isinstance(value, dict) and "id" in value:
                    self.responses.put(value)
        except (OSError, ValueError):
            pass

    def _notify(self, method: str, params: dict) -> None:
        if not self.process or not self.process.stdin:
            return
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", "method": method, "params": params}) + "\n")
        self.process.stdin.flush()

    def call(self, method: str, params: dict | None = None, timeout: float = 15) -> dict:
        self.start() if not self.process else None
        if not self.process or not self.process.stdin:
            raise RuntimeError("Codex 服务未启动")
        with self.lock:
            self.request_id += 1
            request_id = self.request_id
            payload = {"jsonrpc": "2.0", "id": request_id, "method": method}
            if params is not None:
                payload["params"] = params
            self.process.stdin.write(json.dumps(payload) + "\n")
            self.process.stdin.flush()
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                try:
                    response = self.responses.get(timeout=0.3)
                except queue.Empty:
                    continue
                if response.get("id") != request_id:
                    continue
                if "error" in response:
                    raise RuntimeError(response["error"].get("message", "Codex 请求失败"))
                return response.get("result", {})
        raise TimeoutError("Codex 接口超时")

    def read_limits(self) -> dict:
        return self.call("account/rateLimits/read", {"excludeResetCreditDetails": True})

    def send_message(self, thread_id: str) -> None:
        self.call("thread/resume", {"threadId": thread_id}, 20)
        self.call("turn/start", {"threadId": thread_id, "input": [{"type": "text", "text": "111"}], "summary": "concise"}, 20)

    def close(self) -> None:
        if self.process:
            try:
                self.process.terminate()
            except OSError:
                pass
            self.process = None


class QuotaController(QObject):
    usageChanged = Signal()
    detailsChanged = Signal()
    toast = Signal(str)

    def __init__(self):
        super().__init__()
        self.settings = QSettings("CodexQuotaBall", "CodexQuotaBall")
        self.client = CodexClient(find_codex())
        self.automation = find_automation()
        self._remaining = 0
        self._used = 0
        self._reset_at = 0.0
        self._last_update = 0.0
        self._last_error = ""
        self._send_status = "自动发送"
        self._details_open = False
        self._last_sent_reset = float(self.settings.value("lastSentReset", 0) or 0)
        self.poll_timer = QTimer(self)
        self.poll_timer.timeout.connect(self.refresh)
        self.poll_timer.start(POLL_SECONDS * 1000)
        self.clock_timer = QTimer(self)
        self.clock_timer.timeout.connect(self._emit_clock)
        self.clock_timer.start(1000)
        QTimer.singleShot(300, self.refresh)

    def _emit_clock(self):
        self.usageChanged.emit()
        if self._details_open:
            self.detailsChanged.emit()

    def _value(self, name: str):
        return getattr(self, name)

    @Property(int, notify=usageChanged)
    def remaining(self):
        return self._remaining

    @Property(int, notify=usageChanged)
    def used(self):
        return self._used

    @Property(str, notify=usageChanged)
    def countdown(self):
        return format_duration(self._reset_at - time.time())

    @Property(str, notify=usageChanged)
    def resetLabel(self):
        return f"重置 {format_reset(self._reset_at)}"

    @Property(str, notify=usageChanged)
    def sendStatus(self):
        return self._send_status

    @Property(str, notify=usageChanged)
    def error(self):
        return self._last_error

    @Property(bool, notify=detailsChanged)
    def detailsOpen(self):
        return self._details_open

    @Property(str, notify=detailsChanged)
    def channel(self):
        return "已有 Codex 定时任务" if self.automation and self.automation.get("active") else "悬浮球本地发送"

    @Slot()
    def toggleDetails(self):
        self._details_open = not self._details_open
        self.detailsChanged.emit()

    @Slot()
    def closeDetails(self):
        if self._details_open:
            self._details_open = False
            self.detailsChanged.emit()

    @Slot()
    def refresh(self):
        threading.Thread(target=self._refresh_worker, daemon=True).start()

    def _refresh_worker(self):
        try:
            primary = pick_primary(self.client.read_limits())
            if not primary or primary.get("resetsAt") is None:
                raise RuntimeError("没有取得 5 小时窗口")
            used = int(primary.get("usedPercent", 0) or 0)
            reset_at = float(primary["resetsAt"])
            self._apply_usage(used, reset_at)
        except Exception as exc:  # noqa: BLE001
            self._last_error = str(exc)[:120]
            self._send_status = "读取失败"
            self.usageChanged.emit()

    def _apply_usage(self, used: int, reset_at: float):
        old_reset = self._reset_at
        self._used = max(0, min(100, used))
        self._remaining = 100 - self._used
        self._reset_at = reset_at
        self._last_update = time.time()
        self._last_error = ""
        self._send_status = "自动发送"
        if old_reset and reset_at != old_reset and time.time() >= old_reset:
            self._send_after_reset(old_reset)
        self.usageChanged.emit()
        self.detailsChanged.emit()

    def _send_after_reset(self, old_reset: float):
        if old_reset <= self._last_sent_reset:
            return
        self._last_sent_reset = old_reset
        self.settings.setValue("lastSentReset", old_reset)
        if self.automation and self.automation.get("active"):
            self._send_status = "已交给定时任务"
            self.usageChanged.emit()
            return
        target = self.automation.get("target") if self.automation else ""
        if target:
            threading.Thread(target=self._send_worker, args=(target,), daemon=True).start()

    def _send_worker(self, target: str):
        try:
            self.client.send_message(target)
            self._send_status = "已发送 111"
        except Exception as exc:  # noqa: BLE001
            self._last_error = f"发送失败：{str(exc)[:80]}"
            self._send_status = "发送失败"
        self.usageChanged.emit()
        self.detailsChanged.emit()

    @Slot()
    def sendTest(self):
        target = self.automation.get("target") if self.automation else ""
        if target:
            threading.Thread(target=self._send_worker, args=(target,), daemon=True).start()
        else:
            self._last_error = "没有找到目标 Codex 对话"
            self.usageChanged.emit()

    def close(self):
        self.client.close()


class OrbText(QQuickPaintedItem):
    def __init__(self, parent=None):
        super().__init__(parent)
        self._lines = []

    @Property("QVariantList")
    def lines(self):
        return self._lines

    @lines.setter
    def lines(self, value):
        self._lines = value
        self.update()

    def paint(self, painter):
        if len(self._lines) != 4:
            return
        percent, countdown, reset, failed = self._lines
        mac = QGuiApplication.platformName() == "cocoa"
        ui = "PingFang SC" if mac else "Microsoft YaHei"
        digits = QGuiApplication.font().family() if mac else "Segoe UI"
        painter.setRenderHint(QPainter.RenderHint.TextAntialiasing)

        def draw_line(baseline, *runs):
            parts = []
            for label, family, size, color, bold in runs:
                font = QFont(family)
                font.setPixelSize(size)
                font.setWeight(QFont.Weight.DemiBold if bold else QFont.Weight.Normal)
                font.setHintingPreference(QFont.HintingPreference.PreferFullHinting)
                parts.append((label, font, color, QFontMetrics(font).horizontalAdvance(label)))
            width = sum(part[3] for part in parts) + 5 * (len(parts) - 1)
            x = round((self.width() - width) / 2)
            for label, font, color, advance in parts:
                painter.setFont(font)
                painter.setPen(QColor(color))
                painter.drawText(x, baseline, label)
                x += advance + 5

        draw_line(62, (percent, digits, 33, "#FFFFFF", True))
        draw_line(87, ("剩余额度", ui, 14, "#DCE6F2", False))
        draw_line(117, (countdown, digits, 18, "#FFFFFF", True),
                  ("后重置", ui, 14, "#DCE6F2", False))
        draw_line(140, ("读取失败", ui, 14, "#F87171", False) if failed
                  else (reset, digits, 15, "#99C9EA", False))


def main():
    QGuiApplication.setHighDpiScaleFactorRoundingPolicy(Qt.HighDpiScaleFactorRoundingPolicy.RoundPreferFloor)
    QQuickWindow.setTextRenderType(QQuickWindow.TextRenderType.QtTextRendering)
    app = QGuiApplication([])
    qmlRegisterType(OrbText, "QuotaDisplay", 1, 0, "OrbText")
    app.setApplicationName(APP_NAME)
    lock_dir = Path(QStandardPaths.writableLocation(QStandardPaths.AppDataLocation))
    lock_dir.mkdir(parents=True, exist_ok=True)
    instance_lock = QLockFile(str(lock_dir / "codex-quota-ball.lock"))
    instance_lock.setStaleLockTime(3000)
    if not instance_lock.tryLock(100):
        return 0
    controller = QuotaController()
    engine = QQmlApplicationEngine()
    engine.warnings.connect(lambda warnings: print("\n".join(str(w) for w in warnings), flush=True))
    engine.rootContext().setContextProperty("quota", controller)
    qml_path = Path(__file__).with_name("Main.qml")
    engine.load(str(qml_path))
    if not engine.rootObjects():
        return 1
    code = app.exec()
    controller.close()
    return code


if __name__ == "__main__":
    raise SystemExit(main())
