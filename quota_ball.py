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
import tkinter as tk
from datetime import datetime, timezone
from pathlib import Path
from tkinter import messagebox


APP_NAME = "Codex Quota Ball"
WINDOW_MINUTES = 300
POLL_SECONDS = 30
ACCENT = "#22C55E"
ACCENT_2 = "#38BDF8"
INK = "#F8FAFC"
MUTED = "#94A3B8"
PANEL = "#111827"
PANEL_2 = "#1E293B"
BG = "#0F172A"
CLEAR = "#01050A"
BALL_SIZE = 180


def app_dir() -> Path:
    root = os.environ.get("APPDATA") or str(Path.home())
    path = Path(root) / "CodexQuotaBall"
    path.mkdir(parents=True, exist_ok=True)
    return path


def load_config() -> dict:
    path = app_dir() / "config.json"
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {"auto_send": True, "position": None, "last_sent_reset": 0}


def save_config(config: dict) -> None:
    try:
        (app_dir() / "config.json").write_text(
            json.dumps(config, ensure_ascii=False, indent=2), encoding="utf-8"
        )
    except OSError:
        pass


def find_codex() -> str | None:
    for name in ("codex.exe", "codex.cmd", "codex"):
        found = shutil.which(name)
        if found:
            return found
    return None


def find_automation() -> dict | None:
    user_profile = os.environ.get("USERPROFILE") or str(Path.home())
    base = Path(user_profile) / ".codex" / "automations"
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
        interval = re.search(r"INTERVAL=(\d+)", text)
        return {
            "path": str(path),
            "active": bool(status and status.group(1) == "ACTIVE"),
            "target": target.group(1) if target else "",
            "interval": int(interval.group(1)) if interval else 300,
        }
    return None


class CodexClient:
    def __init__(self, executable: str | None):
        self.executable = executable
        self.process: subprocess.Popen | None = None
        self.reader: threading.Thread | None = None
        self.responses: queue.Queue[dict] = queue.Queue()
        self.lock = threading.Lock()
        self.request_id = 0

    def start(self) -> None:
        if not self.executable or self.process:
            return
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
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()
        self.call(
            "initialize",
            {"clientInfo": {"name": "codex-quota-ball", "version": "1.0.0"}},
            timeout=12,
        )
        self._notify("initialized", {})

    def _read(self) -> None:
        process = self.process
        if not process or not process.stdout:
            return
        try:
            for line in process.stdout:
                try:
                    value = json.loads(line)
                except ValueError:
                    continue
                if isinstance(value, dict) and "id" in value:
                    self.responses.put(value)
        except (OSError, ValueError):
            return

    def _notify(self, method: str, params: dict) -> None:
        if not self.process or not self.process.stdin:
            return
        self.process.stdin.write(
            json.dumps({"jsonrpc": "2.0", "method": method, "params": params}) + "\n"
        )
        self.process.stdin.flush()

    def call(self, method: str, params: dict | None = None, timeout: float = 12) -> dict:
        self.start() if not self.process else None
        if not self.process or not self.process.stdin:
            raise RuntimeError("找不到 Codex 命令")
        with self.lock:
            self.request_id += 1
            request_id = self.request_id
            payload = {"jsonrpc": "2.0", "id": request_id, "method": method}
            if params is not None:
                payload["params"] = params
            try:
                self.process.stdin.write(json.dumps(payload) + "\n")
                self.process.stdin.flush()
            except OSError as exc:
                raise RuntimeError("Codex 服务已退出") from exc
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
        raise TimeoutError("Codex 接口响应超时")

    def read_limits(self) -> dict:
        return self.call(
            "account/rateLimits/read", {"excludeResetCreditDetails": True}, timeout=15
        )

    def send_message(self, thread_id: str, text: str = "111") -> None:
        self.call("thread/resume", {"threadId": thread_id}, timeout=20)
        self.call(
            "turn/start",
            {
                "threadId": thread_id,
                "input": [{"type": "text", "text": text}],
                "summary": "concise",
            },
            timeout=20,
        )

    def close(self) -> None:
        if self.process:
            try:
                self.process.terminate()
            except OSError:
                pass
            self.process = None


def pick_primary(data: dict) -> dict | None:
    by_id = data.get("rateLimitsByLimitId") or {}
    codex = by_id.get("codex") if isinstance(by_id, dict) else None
    if not codex:
        codex = data.get("rateLimits")
    if not isinstance(codex, dict):
        return None
    primary = codex.get("primary")
    return primary if isinstance(primary, dict) else None


def format_duration(seconds: float, round_up_minute: bool = False) -> str:
    seconds = max(0, int(seconds))
    if round_up_minute and seconds:
        seconds = int(math.ceil(seconds / 60) * 60)
    hours, remainder = divmod(seconds, 3600)
    minutes, secs = divmod(remainder, 60)
    return f"{hours:02d}:{minutes:02d}:{secs:02d}"


def format_reset(timestamp: float) -> str:
    try:
        return datetime.fromtimestamp(timestamp).strftime("%H:%M")
    except (ValueError, OSError):
        return "--:--"


class QuotaBall:
    def __init__(self) -> None:
        self.config = load_config()
        self.automation = find_automation()
        self.client = CodexClient(find_codex())
        self.root = tk.Tk()
        self.root.title(APP_NAME)
        self.root.overrideredirect(True)
        self.root.attributes("-topmost", True)
        self.root.configure(bg=CLEAR)
        try:
            self.root.wm_attributes("-transparentcolor", CLEAR)
        except tk.TclError:
            pass
        self.root.geometry(f"{BALL_SIZE}x{BALL_SIZE}")
        self.root.resizable(False, False)
        self.root.protocol("WM_DELETE_WINDOW", self.quit)
        self.drag_anchor: tuple[int, int] | None = None
        self.expanded = False
        self.hovered = False
        self.detail_drag_anchor: tuple[int, int] | None = None
        self.remaining = 0
        self.used = 0
        self.reset_at = 0.0
        self.last_error = ""
        self.last_update = 0.0
        self.last_seen_reset = 0.0
        self.send_state = "检查中"
        self.detail: tk.Toplevel | None = None
        self.detail_vars: dict[str, tk.StringVar] = {}
        self._build_ball()
        self._restore_position()
        self.root.after(500, self.refresh)
        self.root.after(1000, self.tick)

    def _build_ball(self) -> None:
        self.canvas = tk.Canvas(self.root, width=BALL_SIZE, height=BALL_SIZE, bg=CLEAR, highlightthickness=0, bd=0)
        self.canvas.pack()
        self.canvas.bind("<ButtonPress-1>", self._drag_start)
        self.canvas.bind("<B1-Motion>", self._drag_move)
        self.canvas.bind("<Double-Button-1>", lambda _event: self.toggle_details())
        self.canvas.bind("<Button-3>", self._menu)
        self.canvas.bind("<Enter>", lambda _event: self._set_hover(True))
        self.canvas.bind("<Leave>", lambda _event: self._set_hover(False))
        self.draw()

    def _set_hover(self, value: bool) -> None:
        self.hovered = value
        self.draw()

    def draw(self) -> None:
        c = self.canvas
        c.delete("all")
        center = BALL_SIZE / 2
        outer = "#3B82F6" if self.hovered else "#334155"
        c.create_oval(6, 6, BALL_SIZE - 6, BALL_SIZE - 6, fill="#020617", outline=outer, width=2)
        c.create_oval(12, 12, BALL_SIZE - 12, BALL_SIZE - 12, outline="#172554", width=1)
        c.create_oval(21, 21, BALL_SIZE - 21, BALL_SIZE - 21, outline="#1E293B", width=9)
        start = 90
        extent = -360 * max(0, min(100, self.remaining)) / 100
        c.create_arc(21, 21, BALL_SIZE - 21, BALL_SIZE - 21, start=start, extent=extent, style="arc", outline=ACCENT, width=9)
        if self.remaining > 0:
            endpoint = math.radians(start + extent)
            dot_x = center + 70 * math.cos(endpoint)
            dot_y = center - 70 * math.sin(endpoint)
            c.create_oval(dot_x - 4, dot_y - 4, dot_x + 4, dot_y + 4, fill=ACCENT, outline="#C7FFE9", width=1)
        c.create_oval(30, 35, 36, 41, fill=ACCENT, outline="")
        c.create_text(42, 38, text="CODEX", anchor="w", fill=ACCENT_2, font=("Segoe UI", 8, "bold"))
        c.create_text(center, 83, text=f"{self.remaining}%", fill=INK, font=("Segoe UI", 28, "bold"))
        c.create_text(center, 110, text="五小时剩余", fill=MUTED, font=("Segoe UI", 9))
        c.create_text(center, 137, text=format_duration(self.reset_at - time.time(), round_up_minute=True), fill=INK, font=("Consolas", 10, "bold"))
        status = "自动发送" if self.config.get("auto_send", True) else "已暂停"
        c.create_text(center, 157, text=status, fill=ACCENT if status == "自动发送" else MUTED, font=("Segoe UI", 8, "bold"))

    def _restore_position(self) -> None:
        pos = self.config.get("position")
        if isinstance(pos, list) and len(pos) == 2:
            try:
                self.root.geometry(f"{BALL_SIZE}x{BALL_SIZE}+{int(pos[0])}+{int(pos[1])}")
                return
            except (TypeError, ValueError):
                pass
        self.root.geometry(f"{BALL_SIZE}x{BALL_SIZE}+40+160")

    def _drag_start(self, event: tk.Event) -> None:
        self.drag_anchor = (event.x_root - self.root.winfo_x(), event.y_root - self.root.winfo_y())

    def _drag_move(self, event: tk.Event) -> None:
        if not self.drag_anchor:
            return
        x = event.x_root - self.drag_anchor[0]
        y = event.y_root - self.drag_anchor[1]
        self.root.geometry(f"{BALL_SIZE}x{BALL_SIZE}+{x}+{y}")
        self.config["position"] = [x, y]

    def _menu(self, event: tk.Event) -> None:
        menu = tk.Menu(self.root, tearoff=False, bg=PANEL_2, fg=INK, activebackground="#2B466D")
        menu.add_command(label="刷新额度", command=self.refresh)
        menu.add_command(label="显示详情", command=self.toggle_details)
        menu.add_command(label="发送测试 111", command=self.send_test)
        menu.add_separator()
        menu.add_checkbutton(label="重置后自动发送", onvalue=True, offvalue=False, variable=tk.BooleanVar(value=self.config.get("auto_send", True)), command=self.toggle_auto_send)
        menu.add_command(label="退出", command=self.quit)
        menu.tk_popup(event.x_root, event.y_root)

    def toggle_auto_send(self) -> None:
        current = bool(self.config.get("auto_send", True))
        self.config["auto_send"] = not current
        save_config(self.config)
        self.send_state = "自动发送" if self.config["auto_send"] else "自动发送已关"
        self.draw()

    def toggle_details(self) -> None:
        if self.detail is not None and self.detail.winfo_exists():
            if self.expanded:
                self.close_details()
            else:
                self.expanded = True
                self.detail.deiconify()
                self.detail.lift()
                self.update_detail()
            return
        self.expanded = True
        self.detail = tk.Toplevel(self.root)
        self.detail.overrideredirect(True)
        self.detail.configure(bg=BG)
        self.detail.attributes("-topmost", True)
        self.detail.geometry(f"360x300+{self.root.winfo_x() + BALL_SIZE + 14}+{max(20, self.root.winfo_y() - 8)}")
        self.detail.resizable(False, False)
        self.detail_vars = {key: tk.StringVar(value="--") for key in ("remaining", "used", "countdown", "reset", "channel", "error")}

        shell = tk.Frame(self.detail, bg=BG, highlightbackground="#334155", highlightthickness=1)
        shell.pack(fill="both", expand=True)
        header = tk.Frame(shell, bg=BG, height=52)
        header.pack(fill="x")
        header.pack_propagate(False)
        header.bind("<ButtonPress-1>", self._detail_drag_start)
        header.bind("<B1-Motion>", self._detail_drag_move)
        tk.Label(header, text="●", bg=BG, fg=ACCENT, font=("Segoe UI", 11, "bold")).pack(side="left", padx=(18, 7))
        title = tk.Label(header, text="CODEX 额度", bg=BG, fg=INK, font=("Segoe UI", 12, "bold"))
        title.pack(side="left")
        title.bind("<ButtonPress-1>", self._detail_drag_start)
        title.bind("<B1-Motion>", self._detail_drag_move)
        tk.Button(header, text="×", command=self.close_details, bg=BG, fg=MUTED, activebackground=PANEL_2, activeforeground=INK, relief="flat", bd=0, font=("Segoe UI", 16), width=3, cursor="hand2").pack(side="right", padx=8)

        hero = tk.Frame(shell, bg=PANEL, highlightbackground="#26364F", highlightthickness=1)
        hero.pack(fill="x", padx=16, pady=(2, 12))
        left = tk.Frame(hero, bg=PANEL)
        left.pack(side="left", padx=(18, 26), pady=14)
        tk.Label(left, text="剩余额度", bg=PANEL, fg=MUTED, font=("Segoe UI", 9)).pack(anchor="w")
        tk.Label(left, textvariable=self.detail_vars["remaining"], bg=PANEL, fg=ACCENT, font=("Segoe UI", 27, "bold")).pack(anchor="w")
        tk.Label(left, textvariable=self.detail_vars["used"], bg=PANEL, fg=MUTED, font=("Segoe UI", 9)).pack(anchor="w")
        right = tk.Frame(hero, bg=PANEL)
        right.pack(side="left", fill="both", expand=True, pady=14)
        tk.Label(right, text="下次重置", bg=PANEL, fg=MUTED, font=("Segoe UI", 9)).pack(anchor="w")
        tk.Label(right, textvariable=self.detail_vars["countdown"], bg=PANEL, fg=INK, font=("Consolas", 15, "bold")).pack(anchor="w", pady=(2, 4))
        tk.Label(right, textvariable=self.detail_vars["reset"], bg=PANEL, fg=ACCENT_2, font=("Segoe UI", 9)).pack(anchor="w")

        info = tk.Frame(shell, bg=BG)
        info.pack(fill="x", padx=18)
        tk.Label(info, text="发送通道", bg=BG, fg=MUTED, font=("Segoe UI", 9)).grid(row=0, column=0, sticky="w", pady=4)
        tk.Label(info, textvariable=self.detail_vars["channel"], bg=BG, fg=INK, font=("Segoe UI", 10, "bold")).grid(row=0, column=1, sticky="e", pady=4)
        tk.Label(info, text="下一条消息", bg=BG, fg=MUTED, font=("Segoe UI", 9)).grid(row=1, column=0, sticky="w", pady=4)
        tk.Label(info, text="111", bg=BG, fg=INK, font=("Consolas", 10, "bold")).grid(row=1, column=1, sticky="e", pady=4)
        info.columnconfigure(1, weight=1)
        tk.Label(shell, textvariable=self.detail_vars["error"], bg=BG, fg="#F87171", font=("Segoe UI", 9), anchor="w").pack(fill="x", padx=18, pady=(3, 3))

        actions = tk.Frame(shell, bg=BG)
        actions.pack(fill="x", padx=16, pady=(6, 16))
        tk.Button(actions, text="刷新额度", command=self.refresh, bg=ACCENT, fg="#052E16", activebackground="#4ADE80", activeforeground="#052E16", relief="flat", bd=0, padx=14, pady=7, cursor="hand2", font=("Segoe UI", 9, "bold")).pack(side="left")
        tk.Button(actions, text="发送测试 111", command=self.send_test, bg=PANEL_2, fg=INK, activebackground="#334155", activeforeground=INK, relief="flat", bd=0, padx=12, pady=7, cursor="hand2", font=("Segoe UI", 9)).pack(side="right")
        self.update_detail()

    def _detail_drag_start(self, event: tk.Event) -> None:
        if self.detail is not None:
            self.detail_drag_anchor = (event.x_root - self.detail.winfo_x(), event.y_root - self.detail.winfo_y())

    def _detail_drag_move(self, event: tk.Event) -> None:
        if self.detail is None or self.detail_drag_anchor is None:
            return
        x = event.x_root - self.detail_drag_anchor[0]
        y = event.y_root - self.detail_drag_anchor[1]
        self.detail.geometry(f"360x300+{x}+{y}")

    def close_details(self) -> None:
        detail = self.detail
        self.detail = None
        self.expanded = False
        if detail is not None:
            try:
                detail.destroy()
            except tk.TclError:
                pass
        self.detail_vars = {}
        self.draw()

    def update_detail(self) -> None:
        if not self.expanded or not getattr(self, "detail", None) or not self.detail.winfo_exists():
            return
        if not self.detail_vars:
            return
        channel = "已有 Codex 定时任务" if self.automation and self.automation.get("active") else "悬浮球本地发送"
        self.detail_vars["remaining"].set(f"{self.remaining}%")
        self.detail_vars["used"].set(f"已使用 {self.used}%")
        self.detail_vars["countdown"].set(format_duration(self.reset_at - time.time(), round_up_minute=True))
        self.detail_vars["reset"].set(f"重置 {format_reset(self.reset_at)}")
        self.detail_vars["channel"].set(channel)
        self.detail_vars["error"].set(self.last_error)
        self.detail.after(1000, self.update_detail)

    def refresh(self) -> None:
        threading.Thread(target=self._refresh_worker, daemon=True).start()

    def _refresh_worker(self) -> None:
        try:
            result = self.client.read_limits()
            primary = pick_primary(result)
            if not primary or primary.get("resetsAt") is None:
                raise RuntimeError("没有取得 5 小时窗口")
            used = int(primary.get("usedPercent", 0) or 0)
            reset_at = float(primary["resetsAt"])
            self.root.after(0, lambda: self._apply_usage(used, reset_at))
        except Exception as exc:  # noqa: BLE001
            self.root.after(0, lambda: self._show_error(str(exc)))

    def _apply_usage(self, used: int, reset_at: float) -> None:
        old_reset = self.reset_at
        self.used = max(0, min(100, used))
        self.remaining = 100 - self.used
        self.reset_at = reset_at
        self.last_update = time.time()
        self.last_error = ""
        self.send_state = "自动发送" if self.config.get("auto_send", True) else "自动发送已关"
        if old_reset and reset_at != old_reset and time.time() >= old_reset:
            self._send_after_reset(old_reset)
        self.draw()
        self.update_detail()

    def _send_after_reset(self, old_reset: float) -> None:
        if not self.config.get("auto_send", True):
            return
        last_sent = float(self.config.get("last_sent_reset", 0) or 0)
        if old_reset <= last_sent:
            return
        if self.automation and self.automation.get("active"):
            self.config["last_sent_reset"] = old_reset
            save_config(self.config)
            self.send_state = "已交给定时任务"
            self.draw()
            return
        self.config["last_sent_reset"] = old_reset
        save_config(self.config)
        threading.Thread(target=self._send_worker, daemon=True).start()

    def _send_worker(self) -> None:
        target = self.automation.get("target") if self.automation else ""
        if not target:
            self.root.after(0, lambda: self._show_error("没有找到目标 Codex 对话"))
            return
        try:
            self.client.send_message(target, "111")
            self.root.after(0, lambda: self._set_send_state("已发送 111"))
        except Exception as exc:  # noqa: BLE001
            self.root.after(0, lambda: self._show_error(f"发送失败：{exc}"))

    def _set_send_state(self, value: str) -> None:
        self.send_state = value
        self.draw()

    def send_test(self) -> None:
        target = self.automation.get("target") if self.automation else ""
        if not target:
            self._show_error("没有找到目标 Codex 对话")
            return
        threading.Thread(target=self._send_worker, daemon=True).start()

    def _show_error(self, message: str) -> None:
        self.last_error = message[:100]
        self.send_state = "读取失败"
        self.draw()
        self.update_detail()

    def tick(self) -> None:
        self.draw()
        if time.time() - self.last_update > POLL_SECONDS:
            self.refresh()
        self.root.after(1000, self.tick)

    def quit(self) -> None:
        self.config["position"] = [self.root.winfo_x(), self.root.winfo_y()]
        save_config(self.config)
        self.client.close()
        self.root.destroy()

    def run(self) -> None:
        self.root.mainloop()


if __name__ == "__main__":
    QuotaBall().run()
