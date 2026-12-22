# API Tester

独立的 HTTP 请求调试与简单 API 测试工具，功能对应 MyTools 的
[`api-tester` 插件](https://github.com/qpingcode/MyTools/tree/main/MyTools.Plugins/Examples/api-tester)。

- 界面：原插件的 Vue/TS/CSS 代码（`web/src/web`、`web/src/shared`）原样保留；
  `web/src/bus/webBus.ts` 替代 `@qping/plugin-bus/web`，把同名 RPC 路由改为发到本地 HTTP 服务。
- 后端：Rust 重写，路由与数据格式与原插件一致（`loadWorkspace`、`startRun`、`pollRun` 等）。
- 窗口：WebView2（wry/tao）打开 `http://127.0.0.1:<随机端口>/?token=<每次启动随机>`。

## 构建

需要 Node.js 18+ 和 Rust 1.85+（edition 2024）。

```powershell
./scripts/build.ps1 -Release
```

脚本会先载入 C++ 工具集完整的 Visual Studio 开发环境（本机 VS 18 缺 `msvcrt.lib`，直接 `cargo build` 会报 LNK1104），再构建前端和 Rust。`-Test` 同时运行 `cargo test`，`-SkipWeb` 跳过前端。
手动执行 cargo 前，先在同一个 PowerShell 里运行 `. ./scripts/dev-environment.ps1; Enter-DeveloperEnvironment`。

`web/dist` 在编译时嵌入可执行文件，所以修改前端后要先 `npm run build` 再 `cargo build`。

## 发布

```powershell
./scripts/publish.ps1
```

以 release 编译后安装到 `C:\soft\ApiTester\api-tester.exe`，并在桌面创建“API Tester”快捷方式。
程序正在运行时会把旧文件改名为 `*.old` 再替换，重启后生效。可选参数：`-Target <目录>`、`-SkipBuild`、`-NoShortcut`。

图标在 `assets/icon.ico`，由 `scripts/make-icon.ps1` 生成；`build.rs` 用 Windows SDK 的 `rc.exe` 把它嵌入 exe，窗口和任务栏也使用它。

## 运行

```powershell
.\target\release\api-tester.exe
```

| 参数 | 说明 |
| --- | --- |
| `--serve` | 不开窗口，只启动服务并打印 URL，可在浏览器里打开 |
| `--port <端口>` | 固定端口（默认随机） |
| `--data-dir <目录>` | 数据目录（默认 `%LOCALAPPDATA%\ApiTester`） |

数据文件与原插件相同：`workspace.json`、`view-state.json`、`history.json`。把原插件数据目录里的这三个文件复制过来即可迁移。

界面语言跟随系统（`zh*` 用中文，其他用英文），也可以用 URL 参数 `lang=zh-CN` / `lang=en-US` 指定。

## 结构

| 路径 | 职责 |
| --- | --- |
| `src/main.rs` | 参数、启动服务和窗口 |
| `src/server.rs` | 静态资源与 `/rpc/{route}`；校验 token 与 Host |
| `src/rpc.rs` | 路由分发，`{ok, value}` / `{ok: false, error}` |
| `src/storage/` | 工作区、视图状态、历史记录的读写与校验 |
| `src/runner.rs` | 单次/批量运行、迭代与延迟、运行时变量、响应缓存上限 |
| `src/engine/` | 执行单个请求：变量替换、认证、请求体、重定向、Cookie、解压与解码 |
| `src/script/` | 前/后置脚本：QuickJS 中运行 Postman `pm` API 子集（2 秒、64 MB 限制） |
| `src/curl.rs` | 导出 cURL |
| `src/urls.rs` | URL 与查询参数编码，与前端 `model.ts` 一致 |

## HTTPS 证书

HTTPS 使用操作系统的 TLS 实现（Windows 上是 SChannel），证书按系统证书库验证，和浏览器一致：
本机受信任的开发证书（如 `dotnet dev-certs https --trust`）、公司根证书都会被接受。
个别请求需要跳过验证时，在请求或集合的“设置”里关闭“验证 TLS 证书”。

## 与原插件的差异

- 发送请求时头名按 Title-Case 发出，响应头名为小写（Node 保留原始大小写）。
- 二进制/multipart 请求体整体读入内存后发送（原插件为流式）。
- 状态行文本使用标准原因短语。
- 主题固定为深色（原插件跟随 MyTools 主题）。
