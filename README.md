# 阅读器 · Rust 版（yueduqi-rs）

用 Rust 重写的本地小说阅读器，是 [Python 版](https://github.com/huopux/yueduqi-novel-reader) 的姊妹项目——同一产品、同一套三层架构，两种语言各实现一遍，用于对照学习。

- **桌面端**：egui / eframe（纯 Rust GUI）
- **Web 端**：axum + 复用单页 HTML 前端（`include_str!` 编译进二进制）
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

# 全部测试（29 个）
cargo test --workspace
```

数据库在 `%LOCALAPPDATA%\yueduqi-rs\reader.db`，与 Python 版的数据目录互不影响。

## 工程结构

```
├── core/      # 核心库：db / repo / parser，错误统一为 CoreError（thiserror）
├── desktop/   # egui 桌面端（bin）；examples/spike.rs 是长文本性能验证
├── web/       # axum Web 端（bin），assets/index.html 为单页前端
└── docs/      # 工程底稿、教学 PPT
```

铁律与 Python 版一致：界面层只调 core 的公开函数，不写 SQL、不解析文件。
Cargo workspace 把这条铁律变成编译期事实：前台想越过 core 直接碰 SQL，得显式加依赖。

---

# 开发教程：这个阅读器是怎么用 Rust 长出来的

## 第 0 步 · 想清楚再动手

**为什么重写**：学新语言最快的办法是在熟悉的领域打仗——需求已经做完一遍，全部精力给语言本身。同一个产品做两遍，还能看清哪些是「设计」（跨语言通用），哪些是「表达」（语言相关）。

**范围**：不做 MVP 分期，功能一次到位（TXT+EPUB、书架、阅读、目录、进度记忆、夜间模式、局域网 Web 版）。

## 第 1 步 · 环境与工具链

Rust 用 rustup 安装，装完就有 `rustc`（编译器）+ `cargo`（包工头）。cargo 一个工具包揽新建项目、装依赖、编译、测试、运行，不用像 Python 那样 pip + venv + pytest 分开装。

```bash
cargo build              # 编译
cargo test --workspace   # 全量测试
cargo run -p yueduqi-desktop
```

**坑一**：crates.io 直连慢/断。解决：配置国内镜像 rsproxy，写入 `~/.cargo/config.toml`：

```toml
[source.crates-io]
replace-with = 'rsproxy-sparse'
[source.rsproxy-sparse]
registry = "sparse+https://rsproxy.cn/index/"
```

`Cargo.lock` 锁定全部依赖版本，换台电脑构建结果一模一样。

## 第 2 步 · core 库：数据层

表结构从 Python 版原样照搬：`books` / `chapters` / `progress`，一条 SQL 不改。

- `sqlite3` 标准库 → **rusqlite**（`bundled` 特性把 SQLite 源码一起编译，零外部依赖）
- 参数化查询几乎长一样：`params![title, author]` 对应 Python 的 `(title, author)`
- 数据目录用 **dirs** crate 取系统路径，不手写 `%LOCALAPPDATA%` 拼接
- 批量插章节用事务：一批要么全进要么不进

### Rust 专属第一课：Result 错误处理

Python 里函数可能抛异常，但签名看不出来，全靠文档和自觉。Rust 把「可能失败」写进返回值类型：

```rust
pub fn parse_epub<R: Read + Seek>(r: R, fallback: &str) -> Result<(String, Vec<(String, String)>), CoreError>
```

- core 库用 **thiserror** 定义错误家谱：`Db / Io / Zip / BadEpub / EmptyEpub`
- `#[from]` 让底层错误自动换算成 `CoreError`
- `?` 运算符 =「出错就返回给调用者」，相当于 try/except 的往上抛，但每一步显式可见
- 漏处理错误 = 编译不过，错误路径被编译器逼着走一遍

### Rust 专属第二课：所有权与借用（借书比喻）

- 每份数据只有一个「主人」，主人没了数据立刻销毁——没有垃圾回收
- 把数据交给别人 = 所有权转移（move），交出去你就不能再碰
- 只想看看？借：`&T` 是「阅览室阅览证」（可同时多人看），`&mut T` 是「外借单」（同一时刻只有一张）
- 铁律：有外借单时不许发阅览证——编译期杜绝「一边读一边改」的整类 bug

## 第 3 步 · core 库：解析层

- **编码**：UTF-8（含 BOM）先试，失败 GB18030 兜底，用 **encoding_rs**
- **分章**：正则规则不变；Rust 侧用 `OnceLock` 把编译好的 `Regex` 缓存成全局单例，第一次用到才编译
- **EPUB**：zipfile + ElementTree → **zip + quick-xml**；HTML 提纯自己写了个小状态机（遇块级标签换行、跳过 script/style、记住第一个 h1-h3 当章节名）
- 泛型 `R: Read + Seek` 让同一个 `parse_epub` 既能读磁盘文件，也能读网页上传的内存字节

**收获**：解析层逻辑零改动可移植，证明它本来就是纯逻辑，与语言无关。

## 第 3.5 步 · spike 先行

最大技术未知数：egui 渲染几十万字的超长章节卡不卡？不猜，先写 100 行小程序实测。

- 方法：生成 30 万字文本，ScrollArea 连续渲染 3 秒，统计每帧耗时
- 结果：**485 帧，平均 0.2ms，P95 0.4ms**
- 结论：整章渲染完全流畅，省掉「切段懒加载」一整块复杂度
- spike 代码留在 `desktop/examples/spike.rs`，随时可复跑：`cargo run --example spike`

## 第 4 步 · 桌面端（egui）

**思维转换**：Qt 控件是长期存在的对象（按钮 `.connect(回调)`，数据变了手动刷新控件）；egui 没有常驻控件——**每帧把界面从头描述一遍**，像游戏渲染循环：

```rust
if ui.button("下一章").clicked() { self.go_chapter(seq + 1) }
```

按钮这一帧被点了，`clicked()` 就返回 true。状态就是普通结构体字段，界面是状态的投影，不存在「控件和数据不同步」。

**两个新坑**：

1. egui 内置字体不含中文！启动时手动加载系统微软雅黑（`msyh.ttc`），否则全是方框
2. 文件选择框用 **rfd** crate（系统原生对话框），不自己画

进度保存三时机不变：翻章、返回书架、关窗（eframe 的 `on_exit` 回调）。夜间模式一行：`ctx.set_visuals(dark/light)`。

### Rust 专属第三课：借用检查器实战（真实编译错误）

1. **可变借用冲突**：手里拿着 `&self.reader` 不放，又想调 `&mut self` 的方法 → 先用不可变借用算出目标章节号，放开手，再做修改
2. **部分移动**：把结构体字段逐个 move 走后，又调用了它的方法 → 先算好方法返回值存起来，再拆结构体
3. **闭包里同时借用 self 的可变与不可变** → 拆成两段顺序代码

心得：借用检查器不是刁难你，它逼你把「什么时候读、什么时候写」想清楚。

## 第 5 步 · Web 端（axum）

- 路由神似 FastAPI：`@app.get(...)` → `.route("/api/books/{id}", get(handler))`
- 状态共享：Python 闭包直接捕获 conn；Rust 必须 `Arc<Mutex<Connection>>`——axum 多线程跑请求，共享可变状态显式加锁，数据竞争在编译期就不可能
- 前端零改动复用：`index.html` 用 `include_str!` 编译进 exe，部署只有一个文件
- 中文文件名乱码坑复现：同样的 latin-1 → UTF-8 还原法
- `--lan` 局域网模式照搬：`0.0.0.0` 绑定 + UDP 假连接取本机 IP

## 两件法宝

**测试**：`cargo test`。测试函数加 `#[test]`，写在源文件旁的 `#[cfg(test)]` 模块里（发布时自动剔除）。29 个测试分布：core 20 + web 7 + desktop 2。egui 没有离屏测试方案，就把界面状态逻辑抽成纯函数测（如章节跳转边界 `clamp_seq`）；Web API 用 axum 的 `oneshot` 不起服务器直接打请求。

**Git + 工程底稿**：先写《工程底稿》（`docs/工程底稿.md`：选型、结构、错误处理约定、验收标准）再开工；每个阶段一个 commit，测试全绿才提交；底稿里预先写好的验收标准最后逐条勾选。

## 真实踩坑记录（Rust 版）

| 踩的坑 | 原因 | 怎么爬出来的 |
|---|---|---|
| crates.io 依赖拉不动 | 网络对 crates.io 不友好 | `~/.cargo/config.toml` 配 rsproxy 镜像 |
| 跑桌面端提示没有 exe | `cargo test` 只构建测试二进制，不产出正常 bin | 先 `cargo build -p 包名` 再运行 |
| Rust Web 启动后看到旧数据 | Python 版服务器还占着 8000 端口 | 新版换 8001；先确认端口是谁在听 |
| egui 中文全是方框 | 内置字体不含 CJK | 加载系统微软雅黑 msyh.ttc |
| 上传中文书名变「未命名」 | 文件名非法 UTF-8 时 axum 直接丢弃 | 浏览器场景用 latin-1 还原法；curl 场景换工具验证 |

## 回顾：同一栋楼，两种盖法

| 主题 | Python 版 | Rust 版 |
|---|---|---|
| 错误处理 | 抛异常 | `Result<T, CoreError>`，编译期强制处理 |
| 数据层 | sqlite3 标准库 | rusqlite（bundled） |
| 桌面 GUI | PySide6（控件常驻 + 信号槽） | egui（每帧重画） |
| Web 后端 | FastAPI | axum（状态共享要 `Arc<Mutex>`） |
| 测试 | pytest + offscreen UI 测试 | cargo test；界面逻辑抽纯函数 |
| 包管理 | pip + venv | cargo workspace |

没变的东西：三层架构、三张表、分章规则、测试思路、Git 节奏——**设计是跨语言的**。

Python 写得快、生态随取随用，原型首选；Rust 编译期消灭整类错误，代价是借用检查器的学习曲线。

## 路线图

- [ ] 全书搜索
- [ ] `cargo build --release` 单文件分发
- [ ] 部署到云服务器
