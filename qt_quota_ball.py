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
from functools import lru_cache
from pathlib import Path

from PySide6.QtCore import (
    QLockFile, QObject, QPoint, Property, QSettings, QStandardPaths, QTimer,
    Signal, Slot, Qt,
)
from PySide6.QtGui import QColor, QCursor, QFont, QFontDatabase, QFontMetrics, QGuiApplication, QPainter, QPen
from PySide6.QtQuick import QQuickPaintedItem, QQuickWindow
from PySide6.QtQml import QQmlApplicationEngine, qmlRegisterType


APP_NAME = "Codex Quota Ball"
POLL_SECONDS = 30
SEND_ERROR_TTL = 60

# Porcelain Instrument palette (mirrors Main.qml root color tokens)
PALETTE = {
    "textPrimary": "#1C2E26",
    "textSecondary": "#52665B",
    "textMuted": "#5B6F64",
    "textAccent": "#247548",
    "textDanger": "#AE3A34",
    "divider": "#D4DFD5",
}

UUID_RE = re.compile(
    r"\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b",
    re.IGNORECASE,
)


@lru_cache(maxsize=1)
def ui_font_family() -> str:
    if QGuiApplication.platformName() == "cocoa":
        return "PingFang SC"
    families = QFontDatabase.families()
    return "Microsoft YaHei UI" if "Microsoft YaHei UI" in families else "Microsoft YaHei"


@lru_cache(maxsize=1)
def digit_font_family() -> str:
    return QGuiApplication.font().family() if QGuiApplication.platformName() == "cocoa" else "Segoe UI"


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


def _sanitize_error(text: str) -> str:
    text = UUID_RE.sub("当前对话", str(text or ""))
    text = text.splitlines()[0] if text else ""
    text = re.sub(r'"[A-Za-z_][A-Za-z0-9_]*"\s*:', " ", text)
    text = re.sub(r"[{}\[\]]", " ", text)
    text = re.sub(r"\s+", " ", text).strip()
    return text[:90]


def friendly_read_error(exc: Exception) -> str:
    """Map low-level Codex read failures to short, non-technical Chinese copy."""
    raw = str(exc)
    lowered = raw.lower()
    if "找不到 codex 命令" in lowered or "未找到 codex" in lowered or "filenotfounderror" in lowered:
        return "未找到 Codex 命令，请检查安装"
    if isinstance(exc, TimeoutError) or "timeout" in lowered or "超时" in raw:
        return "Codex 响应超时，正在重试"
    if any(token in lowered for token in ("login", "auth", "unauthorized", "token", "401", "403")) or "登录" in raw:
        return "尚未登录 Codex"
    if "没有取得 5 小时窗口" in raw or "rateLimitsByLimitId" in raw or "rateLimits" in raw:
        return "暂未获取到额度数据，正在重试"
    if "json" in lowered or "expecting value" in lowered or "decode" in lowered:
        return "Codex 返回格式异常，正在重试"
    return "额度读取失败，请稍后重试"


def friendly_send_error(error: Exception) -> str:
    message = _sanitize_error(error)
    lowered = message.lower()
    if "already" in lowered and ("turn" in lowered or "running" in lowered):
        return "当前 Codex 对话正在执行，请稍后再试"
    if isinstance(error, TimeoutError) or "timeout" in lowered or "超时" in message:
        return "Codex 响应超时，正在重试"
    if any(token in lowered for token in ("login", "auth", "unauthorized", "401", "403")) or "登录" in message:
        return "尚未登录 Codex"
    return message or "发送失败，请稍后重试"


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
                    raise RuntimeError(_sanitize_error(response["error"].get("message", "Codex 请求失败")))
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
    countdownChanged = Signal()
    sendStateChanged = Signal()
    busyChanged = Signal()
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
        self._has_usage = False
        self._read_failed = True
        self._read_error = ""
        self._send_status = self._default_send_status()
        self._send_error = ""
        self._send_error_at = 0.0
        self._is_refreshing = False
        self._is_sending = False
        self._details_open = False
        self._countdown_text = "--:--"
        self._reset_label_text = "重置 --:--"
        self._last_sent_reset = float(self.settings.value("lastSentReset", 0) or 0)
        self.poll_timer = QTimer(self)
        self.poll_timer.timeout.connect(self._poll_refresh)
        self.poll_timer.start(POLL_SECONDS * 1000)
        self.clock_timer = QTimer(self)
        self.clock_timer.timeout.connect(self._emit_clock)
        self.clock_timer.start(1000)
        QTimer.singleShot(300, self._poll_refresh)

    def _default_send_status(self) -> str:
        return "由定时任务发送" if (self.automation and self.automation.get("active")) else "重置后自动发送"

    def _emit_clock(self):
        """Dirty-checked text tick: only emit when the formatted strings change."""
        if self._reset_at <= 0:
            return
        countdown = format_duration(self._reset_at - time.time())
        reset_label = f"重置 {format_reset(self._reset_at)}"
        if countdown != self._countdown_text or reset_label != self._reset_label_text:
            self._countdown_text = countdown
            self._reset_label_text = reset_label
            self.countdownChanged.emit()

    def _value(self, name: str):
        return getattr(self, name)

    @Property(int, notify=usageChanged)
    def remaining(self):
        return self._remaining

    @Property(int, notify=usageChanged)
    def used(self):
        return self._used

    @Property(bool, notify=usageChanged)
    def hasUsage(self):
        return self._has_usage

    @Property(str, notify=countdownChanged)
    def countdown(self):
        return self._countdown_text

    @Property(str, notify=countdownChanged)
    def resetLabel(self):
        return self._reset_label_text

    @Property(bool, notify=usageChanged)
    def readFailed(self):
        return self._read_failed

    @Property(str, notify=usageChanged)
    def readError(self):
        return self._read_error

    @Property(str, notify=sendStateChanged)
    def sendStatus(self):
        return self._send_status

    @Property(str, notify=sendStateChanged)
    def sendError(self):
        return self._send_error

    @Property(bool, notify=busyChanged)
    def isRefreshing(self):
        return self._is_refreshing

    @Property(bool, notify=busyChanged)
    def isSending(self):
        return self._is_sending

    @Property(str, notify=usageChanged)
    def error(self):
        """Compatibility alias only; QML must use readError / sendError."""
        return self._read_error or self._send_error

    @Property(bool, notify=detailsChanged)
    def detailsOpen(self):
        return self._details_open

    @Property(str, notify=detailsChanged)
    def channel(self):
        return "已有 Codex 定时任务" if self.automation and self.automation.get("active") else "悬浮球本地发送"

    @Slot(int, int, int, int, result=bool)
    def cursorInsideRect(self, x: int, y: int, width: int, height: int):
        """Global cursor position check used by QML hover guards during window resize."""
        pos = QCursor.pos()
        return x <= pos.x() <= x + width and y <= pos.y() <= y + height

    @Slot(int, int, result="QVariantList")
    def screenGeometryForPoint(self, x: int, y: int):
        """Return [x, y, width, height] of the availableGeometry of the screen at (x, y)."""
        screen = QGuiApplication.screenAt(QPoint(int(x), int(y))) or QGuiApplication.primaryScreen()
        if screen is None:
            return [0, 0, 1280, 720]
        rect = screen.availableGeometry()
        return [rect.x(), rect.y(), rect.width(), rect.height()]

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
        """User-triggered refresh: single-flight and clears retained send errors."""
        if self._is_refreshing:
            return
        threading.Thread(target=self._refresh_worker, args=(True,), daemon=True).start()

    def _poll_refresh(self):
        if self._is_refreshing:
            return
        threading.Thread(target=self._refresh_worker, args=(False,), daemon=True).start()

    def _refresh_worker(self, manual: bool):
        if self._is_refreshing:
            return
        self._is_refreshing = True
        self.busyChanged.emit()
        try:
            primary = pick_primary(self.client.read_limits())
            if not primary or primary.get("resetsAt") is None:
                raise RuntimeError("没有取得 5 小时窗口")
            used = int(primary.get("usedPercent", 0) or 0)
            reset_at = float(primary["resetsAt"])
            self._apply_usage(used, reset_at, manual)
        except Exception as exc:  # noqa: BLE001
            self._read_failed = True
            self._read_error = friendly_read_error(exc)
            self.usageChanged.emit()
        finally:
            self._is_refreshing = False
            self.busyChanged.emit()

    def _apply_usage(self, used: int, reset_at: float, manual: bool):
        old_reset = self._reset_at
        self._used = max(0, min(100, used))
        self._remaining = 100 - self._used
        self._reset_at = reset_at
        self._last_update = time.time()
        self._has_usage = True
        self._read_failed = False
        self._read_error = ""
        countdown = format_duration(reset_at - time.time())
        reset_label = f"重置 {format_reset(reset_at)}"
        texts_changed = countdown != self._countdown_text or reset_label != self._reset_label_text
        self._countdown_text = countdown
        self._reset_label_text = reset_label

        if manual or not self._send_error or (time.monotonic() - self._send_error_at) > SEND_ERROR_TTL:
            self._send_error = ""
            if not self._is_sending:
                self._send_status = self._default_send_status()
        elif not self._is_sending:
            self._send_status = "发送失败"

        self.usageChanged.emit()
        self.sendStateChanged.emit()
        if texts_changed:
            self.countdownChanged.emit()
        if old_reset and reset_at != old_reset and time.time() >= old_reset:
            self._send_after_reset(old_reset)

    def _send_after_reset(self, old_reset: float):
        if old_reset <= self._last_sent_reset:
            return
        self._last_sent_reset = old_reset
        self.settings.setValue("lastSentReset", old_reset)
        if self.automation and self.automation.get("active"):
            self._send_status = "由定时任务发送"
            self.sendStateChanged.emit()
            return
        target = self.automation.get("target") if self.automation else ""
        if target and not self._is_sending:
            self._is_sending = True
            self._send_status = "自动发送中…"
            self.busyChanged.emit()
            self.sendStateChanged.emit()
            threading.Thread(target=self._send_worker, args=(target, True), daemon=True).start()

    def _send_worker(self, target: str, auto: bool = False):
        try:
            self.client.send_message(target)
            self._send_error = ""
            self._send_error_at = 0.0
            self._send_status = "已自动发送 111" if auto else "测试已发送"
        except Exception as exc:  # noqa: BLE001
            self._send_error = f"发送失败：{friendly_send_error(exc)}"
            self._send_error_at = time.monotonic()
            self._send_status = "发送失败"
        finally:
            self._is_sending = False
            self.busyChanged.emit()
            self.sendStateChanged.emit()

    @Slot()
    def sendTest(self):
        if self._is_sending:
            return
        if self.automation and self.automation.get("active"):
            self._send_error = ""
            self._send_error_at = 0.0
            self._send_status = "由定时任务发送"
            self.sendStateChanged.emit()
            return
        target = self.automation.get("target") if self.automation else ""
        if not target:
            self._send_error = "没有找到目标 Codex 对话"
            self._send_error_at = time.monotonic()
            self._send_status = "发送失败"
            self.sendStateChanged.emit()
            return
        self._is_sending = True
        self._send_status = "测试发送中…"
        self.busyChanged.emit()
        self.sendStateChanged.emit()
        threading.Thread(target=self._send_worker, args=(target, False), daemon=True).start()

    def close(self):
        self.poll_timer.stop()
        self.clock_timer.stop()
        self.client.close()


class OrbText(QQuickPaintedItem):
    """Porcelain Instrument 128px orb typography, rendered in local 128x128 coordinates."""

    linesChanged = Signal()

    def __init__(self, parent=None):
        super().__init__(parent)
        self._lines = []

    @Property("QVariantList", notify=linesChanged)
    def lines(self):
        return self._lines

    @lines.setter
    def lines(self, value):
        if value == self._lines:
            return
        self._lines = list(value) if value is not None else []
        self.linesChanged.emit()
        self.update()

    @staticmethod
    def _font(family: str, size: int, weight: QFont.Weight, letter_spacing: float = 0.0) -> QFont:
        font = QFont(family)
        font.setPixelSize(size)
        font.setWeight(weight)
        font.setHintingPreference(QFont.HintingPreference.PreferDefaultHinting)
        if letter_spacing:
            try:
                font.setLetterSpacing(QFont.SpacingType.AbsoluteSpacing, letter_spacing)
            except AttributeError:
                pass
        return font

    def paint(self, painter):
        if len(self._lines) < 6:
            return
        percent, countdown, reset, failed, reading, low = self._lines[:6]
        failed = bool(failed)
        reading = bool(reading)
        low = bool(low)
        scale = self.width() / 128.0
        if scale <= 0:
            return

        ui = ui_font_family()
        digits = digit_font_family()
        w400 = QFont.Weight.Normal
        w500 = QFont.Weight.Medium
        w600 = QFont.Weight.DemiBold

        painter.save()
        painter.setRenderHint(QPainter.RenderHint.TextAntialiasing, True)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        painter.scale(scale, scale)

        def draw_runs(baseline: int, runs, gap: int = 0, fixed_advances=None):
            advances = []
            for index, (label, font, _color) in enumerate(runs):
                if fixed_advances and fixed_advances[index] is not None:
                    advances.append(fixed_advances[index])
                else:
                    advances.append(QFontMetrics(font).horizontalAdvance(label))
            total = sum(advances) + gap * (len(runs) - 1)
            x = round((128 - total) / 2)
            for index, (label, font, color) in enumerate(runs):
                painter.setFont(font)
                painter.setPen(QColor(color))
                painter.drawText(x, baseline, label)
                x += advances[index] + gap

        # Row 1, baseline 46: 28 (30/600) + % (16/500), 2px gap; -- (26/600) on failure
        if failed:
            draw_runs(46, [("--", self._font(digits, 26, w600), PALETTE["textMuted"])])
        else:
            draw_runs(
                46,
                [
                    (str(percent), self._font(digits, 30, w600),
                     PALETTE["textDanger"] if low else PALETTE["textPrimary"]),
                    ("%", self._font(digits, 16, w500), PALETTE["textSecondary"]),
                ],
                gap=2,
            )

        # Row 2, baseline 63: 剩余额度 (11/400, letterSpacing 0.5)
        draw_runs(
            63,
            [("剩余额度", self._font(ui, 11, w400, 0.5), PALETTE["textSecondary"])],
        )

        # Divider 18x1 @ y=71
        painter.setPen(QPen(QColor(PALETTE["divider"]), 1))
        painter.drawLine(55, 71, 73, 71)

        # Row 3, baseline 86: countdown (16/600, fixed 00:00 advance) + 后重置 (11/400), 5px gap
        cd_font = self._font(digits, 16, w600)
        cd_advance = QFontMetrics(cd_font).horizontalAdvance("00:00")
        draw_runs(
            86,
            [
                ("--:--" if failed else str(countdown), cd_font,
                 PALETTE["textMuted"] if failed else PALETTE["textPrimary"]),
                ("后重置", self._font(ui, 11, w400), PALETTE["textSecondary"]),
            ],
            gap=5,
            fixed_advances=[cd_advance, None],
        )

        # Row 4, baseline 103: reset time / 读取失败 / 读取中 (11/500)
        if failed:
            draw_runs(103, [("读取失败", self._font(ui, 11, w500), PALETTE["textDanger"])])
        elif reading:
            draw_runs(103, [("读取中", self._font(ui, 11, w500), PALETTE["textSecondary"])])
        else:
            draw_runs(103, [(str(reset), self._font(digits, 11, w500), PALETTE["textAccent"])])

        painter.restore()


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
