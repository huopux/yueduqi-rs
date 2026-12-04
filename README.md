# 阅读器 · Rust 版（yueduqi-rs）

用 Rust 重写的本地小说阅读器，是 [Python 版](https://github.com/huopux/yueduqi-novel-reader) 的姊妹项目——同一产品、同一套三层架构，两种语言各实现一遍，用于对照学习。

- **桌面端**：egui / eframe（纯 Rust GUI）
- **Web 端**：axum + 复用单页 HTML 前端
- **核心库**：rusqlite（内嵌 SQLite）、encoding_rs（编码）、zip + quick-xml（EPUB）、regex（分章）

## 功能

- 导入 TXT（UTF-8 / GBK 自动识别，按「第X章」分章）与 EPUB
- 书架：进度百分比、删除；阅读：翻章、目录侧栏跳转、字号调节
- 进度记忆：章节号 + 滚动位置，关窗自动保存
- 夜间模式；Web 端 `--lan` 局域网模式（手机同 WiFi 可看）

## 运行

```bash
# 桌面端
cargo run -p yueduqi-desktop --release

# Web 端（本机，http://127.0.0.1:8000）
cargo run -p yueduqi-web --release

# Web 端（局域网，手机可访问）
cargo run -p yueduqi-web --release -- --lan --port 8000

# 全部测试
cargo test --workspace
```

数据库在 `%LOCALAPPDATA%\yueduqi-rs\reader.db`，与 Python 版的数据目录互不影响。

## 工程结构

```
├── core/      # 核心库：db / repo / parser，错误统一为 CoreError（thiserror）
├── desktop/   # egui 桌面端（bin）；examples/spike.rs 是长文本性能验证
├── web/       # axum Web 端（bin），assets/index.html 为单页前端
└── docs/      # 工程底稿
```

铁律与 Python 版一致：界面层只调 core 的公开函数，不写 SQL、不解析文件。

## 与 Python 版的对照看板

| 主题 | Python 版 | Rust 版 |
|---|---|---|
| 错误处理 | 抛异常 | `Result<T, CoreError>`，编译期强制处理 |
| 数据层 | sqlite3 标准库 | rusqlite（bundled） |
| 桌面 GUI | PySide6（QWidget） | egui（即时模式） |
| Web 后端 | FastAPI | axum |
| 测试 | pytest + offscreen UI 测试 | cargo test；界面逻辑抽纯函数 |
| 包管理 | pip + venv | cargo workspace |

详细设计见 `docs/工程底稿.md`。
