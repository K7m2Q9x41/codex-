# Codex 额度悬浮球（Rust 版）

桌面会出现一个始终置顶的悬浮球，采用「瓷白仪表」视觉，纯 Rust 原生实现（winit/eframe + Win32），无需 Python / Qt 运行时。

- 中间数字是 Codex 五小时窗口的剩余百分比。
- 下方时间是距离下一次重置的倒计时。
- 鼠标悬停悬浮球展开居中胶囊预览；按住左键拖动可移动位置；双击悬浮球打开或关闭详情窗，详情窗内可按 Esc 关闭。
- 右键悬浮球弹出原生菜单：打开详情 / 立即刷新 / 退出悬浮球。
- 详情窗提供「刷新额度」「发送测试 111」与「退出」按钮。
- 程序会优先复用 Codex 里已有的“每 5 小时发送 111”任务，避免重复发送。
- 额度数据来自本机已登录的 Codex。Codex 退出或登出时，悬浮球会显示读取失败。
- 透明区域使用 Win32 `WM_NCHITTEST -> HTTRANSPARENT` 精确穿透，不拦截桌面点击；主球恒定 128px 不随展开动画缩放，避免过渡期出现半圆裁切。

## 运行与构建

- `启动悬浮球.bat`：启动根目录下的发布版 `codex-quota-ball.exe`。
- `退出悬浮球.bat`：优雅关闭悬浮球（先 WM_CLOSE，超时后强制结束）。
- `打包悬浮球.bat`：一键打包——`cargo build --release` 后把 exe 复制到项目根目录，构建前自动结束运行中的实例，完成后可选择立即重启悬浮球。
- 直接运行 `codex-quota-ball.exe` 即可，单文件、零依赖。
- 从源码构建：`cargo build --release`，产物在 `target\release\codex-quota-ball.exe`。

配置沿用 `%APPDATA%\CodexQuotaBall\CodexQuotaBall.ini`。单实例保护使用 Windows 命名互斥体（`Local\CodexQuotaBallSingleInstance`），进程退出自动释放，无残留锁文件问题。

根目录的 `qt_quota_ball.py`、`Main.qml` 等为早期 Python/Qt 版本，保留作为参考。
