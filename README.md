# Gotify Desktop

轻量、低内存、本地归档优先的跨平台 [Gotify](https://gotify.net/) 桌面客户端（优先打磨 Windows 10/11 体验，同时支持 macOS 与 Linux）。

基于 **Tauri 2 (Rust) + Svelte 5 + Tailwind CSS v4 + SQLite** 构建。

---

## 核心特性

### 极致轻量与后台驻留
- **关闭窗口即释放前端内存**：启用关闭到托盘后，点击关闭按钮会直接销毁 WebView2 前端窗口，仅保留纯 Rust 后台 WebSocket 长连接与系统托盘常驻；左键点击托盘图标可秒级重建界面并恢复上次窗口尺寸与位置。
- **单实例保护**：重复启动自动唤醒并聚焦已有托盘窗口，避免多开重复推送。
- **紧凑安装包**：Windows NSIS 安装包约 **3 MB**，MSI 安装包约 **4 MB**（依赖系统自带 WebView2）。

### 多服务器与实时推送
- **多服务器集中管理**：同时连接多个 Gotify 服务端，支持账号密码登录（自动注册设备 Client Token）与仅 Client Token 模式，支持内网自签名 HTTPS 证书（REST 与 WebSocket 均生效）。
- **断线重连与心跳保活**：WebSocket 内置 30 秒 Ping/Pong 心跳检测与指数退避自动重连；断线重连自动补拉最近消息；收到未同步的新应用消息时后台自动刷新应用名称。
- **兼容性强**：完整支持 **Gotify v2 与 v3**（包括 v3 隐藏旧 App Token 场景下的 Client Token 发送、安全接口重置 Token 等）。

### 验证码智能识别与弹窗交互
- **智能提取短信 / 邮件 OTP 验证码**：自动识别中英文验证码，精准过滤快递取件码、银行卡尾号、年份与时间戳等干扰数字。
- **自定义右下角提醒弹窗**：
  - 带 **一键复制验证码** 与 **已读** 快捷按钮；复制验证码后可自动消除未读数。
  - 连收多条推送时支持 **`‹ 1/N ›` 队列切换**，不互相覆盖；支持轻量 Web Audio 提示音与测试弹窗预览。
- **托盘快捷菜单**：实时悬停显示总未读数，支持 **「复制最近验证码」**（无需打开主窗口）及通知暂停/恢复与主界面的双向同步。

### 本地 SQLite 归档与防误删
- **本地归档优先**：所有消息写入本地 SQLite（WAL + FTS5），支持关键字实时搜索高亮、按应用/状态/标星/时间段筛选以及滚动分页加载。
- **导出与热备份**：支持一键导出 JSON、UTF-8 BOM CSV（Windows Excel 直接打开不乱码），以及基于 `VACUUM INTO` 的在线 SQLite `.db` 热备份。
- **免打扰与静默过滤**：支持定时免打扰时段（支持跨午夜，可选验证码穿透）以及不区分大小写的静默关键词过滤（可选自动标为已读）。
- **安全保护**：修改/删除服务器、删除远程应用、吊销客户端等高风险操作均有明确二次确认；删除或清空 Gotify 服务端消息强制要求校验服务器密码。

### 桌面端操作体验
- **一体化自定义无边框标题栏**，支持深色 / 浅色 / 跟随系统主题切换，支持 **紧凑 14px / 标准 15px / 舒适 16px** 全局阅读字号调节。
- **全局快捷键**：

| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl + F` | 聚焦搜索框（搜索框内按 `Esc` 清空/失焦） |
| `Ctrl + N` | 打开发送消息弹窗 |
| `↑` / `↓` | 切换上下条消息并自动滚动跟随 |
| `Esc` | 关闭当前弹窗 |

---

## 下载安装

前往 [GitHub Releases](https://github.com/Mding996/gotify-desktop-tauri/releases) 下载对应平台安装包：
- **Windows**：推荐 `*-setup.exe`（NSIS 安装器）或 `*.msi`
- **macOS**：`*.dmg`（Apple Silicon / Intel）
- **Linux**：`*.AppImage` / `*.deb`

---

## 本地开发与构建

### 环境要求
- Node.js 20+
- Rust stable toolchain
- Windows 需安装 Microsoft Edge WebView2 与 MSVC Build Tools（macOS 需 Xcode CLI Tools，Linux 需 `libwebkit2gtk-4.1-dev` 等 Tauri 依赖）

### 常用命令

```bash
# 安装前端依赖
npm install

# 前端类型检查
npm run check

# 启动桌面端开发模式
npm run tauri dev

# 构建 Release 正式版与系统安装包
npm run tauri build
```

### 运行测试

```bash
# Rust 单元测试（SQLite 迁移/导出/热备份、OTP 提取、免打扰与关键词规则等）
cd src-tauri
cargo test

# 如需针对真实 Gotify 服务器运行端到端验证（测试后会自动清理临时测试数据）：
# Linux/macOS:
#   GOTIFY_TEST_URL="https://your-gotify.example.com" GOTIFY_TEST_USER="admin" GOTIFY_TEST_PASS="your-pass" cargo test e2e_live_verification -- --ignored --nocapture
```

---

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
