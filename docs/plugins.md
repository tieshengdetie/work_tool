# WorkTool 插件 SDK 1.0

## 开发与打包

从 `plugins/example-notes` 开始。一个插件目录包含 `manifest.json`、PNG 图标和 `main.ts`，可以使用 Vue 组件或直接挂载 DOM。使用仓库根目录的 Node 依赖构建。

```bash
npm ci
npm run plugin:build -- plugins/example-notes
npm run plugins:official
```

单插件构建输出到 `.worktool-packages/`，官方目录输出到 `.worktool-packages/official/`。在 WorkTool 启动器中打开「插件中心」，选择「安装本地包」，检查清单与权限后点击「安装」。安装提交后启动器立即重新索引。示例可用 `随手记`、`便签` 或 `notes` 搜索。卸载保留存储数据。同一插件 ID 重新安装后继续读取原有键值。需要删除时在卸载前打开插件详情，单独选择「清除存储数据」。

清单中的 `id` 和 `features[].id` 使用小写 ASCII 字母、数字与短横线，必须以字母开头，最多 48 字符。插件内的功能 ID 必须唯一。更新时沿用这两个 ID 并提升 `version`。`minimumSdk` 是最低可用的 SDK 版本，当前宿主支持 `1.0.0`。`features` 的顺序决定默认入口，每个入口有 `name`、`aliases` 和可选的 `input`。`json-container` 匹配 JSON 对象与数组，`text-prefix` 匹配指定 `prefix`。`image-url` 匹配单个 HTTP 或 HTTPS 图片网址，检查路径最后一段的 JPG、JPEG、PNG、WebP、GIF、BMP、SVG 后缀，忽略后缀大小写。传给插件的图片网址会去除首尾空白并保留原有查询参数和片段。规则使用 `maxBytes` 限制原始 UTF-8 数据，最大 1 MiB。

`.wtplugin` 是版本为 `1` 的 JSON 容器。`files` 按文件名存储 `data` 和 `sha256`，数据使用 Base64 编码。清单、PNG 图标、单个 IIFE 脚本和 CSS 为必备文件。资源名称使用普通文件名。宿主验证版本、来源、哈希、图标和资源路径后写入新版本包，再原子替换注册表。更新或卸载前需要关闭该插件的工作区。宿主拒绝降级，校验失败时继续使用已安装版本。

## SDK 调用

```ts
import { activation, clipboard, files, storage, unwrap, workspace } from '../sdk'

const { feature, input } = await activation()
const draft = unwrap(await storage.get<string>('note'))
unwrap(await storage.set('note', draft ?? input ?? ''))
await workspace.dirty(false)
```

所有调用返回 `Result<T>`。用 `unwrap()` 将错误交给页面的错误状态。使用 `workspace.dirty(true)` 报告未保存内容。返回启动器与分离窗口会保留当前运行实例。关闭工作区会结束会话。输入匹配内容只会传给当次运行实例。

| 清单权限 | SDK 能力 |
| --- | --- |
| `storage` | 按插件 ID 读写键值，支持 `compareAndSet`。每个值最多 1 MiB。 |
| `clipboard.read`、`clipboard.write` | 读取或写入最多 1 MiB 文本。 |
| `files.readText` | 打开原生文件选择器并读取用户选中的 UTF-8 文本。 |
| `worker` | 已验证的官方包可通过 `worker.call(method, input)` 调用平台进程。 |
| `native.clipboard` | 官方「剪贴板」专用。宿主负责加密历史、原生格式、拖拽和经目标校验的跨应用粘贴。 |
| `native.screenshot` | 官方「截图」专用。宿主负责冻结显示器画面、复制、保存 PNG 和创建置顶窗口。 |

普通包在无同源权限的 iframe 中运行，通过绑定到该运行实例的 `MessagePort` 访问 SDK。宿主从窗口绑定取得插件 ID，在 Rust 层校验权限。域名和应用级网络连接由受信任的官方工作进程实现。JSON 和题目查询声明 `images.remote` 用于加载业务图片。题目查询与身份验证器各有专用宿主适配入口，包括环境凭据、系统剪贴板和文件选择。

剪贴板的专用调用通过 `native.clipboard.*` 进入宿主，要求官方签名或内置来源、固定插件 ID 以及清单权限。宿主从自身会话获取粘贴目标，接受已存历史条目的 ID 来执行复制、粘贴或拖拽。两个入口共用一个工作区。历史变更通知只携带信号，通过工作区转发给剪贴板插件。

## 截图

在插件中心的官方目录安装并启用「截图」，然后从启动器搜索「截图」或 `screenshot`。在「设置 → 插件设置 → 截图」可录入或清除全局快捷键，首次安装时快捷键为空。需要捕获右键菜单或悬停提示时，先让其显示，再按全局快捷键。

启动截图时会高亮鼠标下的窗口。移动鼠标可预览其他窗口，单击确认，或直接拖动框选。鼠标停在桌面空白处时，可单击选中当前显示器。拖动选区或手柄可调整范围，方向键每次移动一个物理像素。工具栏支持矩形、箭头、文字和实心遮挡。按 Ctrl/Cmd+Z 撤销，按 Ctrl/Cmd+Shift+Z 重做。点击完成、按回车或双击选区会复制成品。「保存」打开系统 PNG 保存对话框。按 Esc 或右键可退出当前编辑步骤并继续取消截图。

点「置顶」会关闭截图遮罩，在选区附近打开独立浮窗。可按住图片拖到任意显示器，点击图片右上角关闭。已有浮窗在下一次截图期间仍可使用。macOS 如提示缺少权限，请在「系统设置 → 隐私与安全性 → 屏幕录制」或「屏幕与系统音频录制」允许 WorkTool，退出并重新打开应用后再截图。

截图的 `native.screenshot.info` 返回窗口对应的会话、模式和当前显示器尺寸。`claim`、`release` 管理唯一选区，`cancel` 结束会话。`frame` 返回绑定到窗口的 PNG 二进制数据。`copy`、`save`、`pin` 接收会话标识、物理像素选区及合成后的 PNG 二进制数据。消息端口转移 `ArrayBuffer`，Rust 校验官方来源、权限和窗口绑定。置顶窗口只可读取自己的成品，并支持 `drag`、`close`。

## 平台进程与签名

官方本机插件可以在源清单声明 `worker`，并在 `native/` 下提供独立 Cargo 项目。打包器按 `TAURI_ENV_TARGET_TRIPLE` 构建平台二进制。每行发送一个 UTF-8 JSON 请求，形如 `{"version":1,"operation":"name","args":{}}`，工作进程每行回应 `{"ok":true,"data":{}}` 或 `{"ok":false,"error":"message"}`。宿主采用独立的标准输入输出管道，按插件生命周期管理子进程。授权的工作进程使用当前用户的系统能力。

随宿主嵌入的包通过与内置字节匹配建立来源信任。独立分发更新需要部署方提供 Ed25519 签名。构建宿主时设置 `WORKTOOL_PLUGIN_SIGNING_PUBLIC_KEY` 为 Base64 编码的 32 字节公钥。构建官方更新时设置 `WORKTOOL_PLUGIN_SIGNING_KEY` 为 PEM 私钥文件路径。签名覆盖 `worktool-plugin-v1` 加换行，随后是按资源名排序的 `文件名 SHA-256` 行，每行以换行结束。包含工作进程时，签名覆盖对应平台二进制。部署方可在签包前对平台进程应用自己的系统代码签名流程。

## 升级与发布

`0.1.x` 升级时使用原配置目录和插件 ID。首次生成注册表时恢复仍在官方目录中的原内置插件。收藏、历史、插件数据、日程及保险库文件继续使用原存储规则，旧题目查询环境偏好在首次打开工作区时迁移。全新安装预装 JSON 工具，其他官方插件可从内置目录安装。

在 macOS 使用 `npm run dist:mac` 生成 DMG（优先使用 `APPLE_SIGNING_IDENTITY`、其次自动检测本机 `WorkTool Local Signing` 自签名证书，最后回退到 ad-hoc 签名；可运行 `npm run mac:cert` 一次性创建本地证书以避免覆盖安装后录屏等 TCC 权限失效）。在 Windows 使用 `npm run dist:win` 生成 NSIS 安装程序。仓库保留 Apple Silicon 发布工作流，另提供 Windows 构建与测试工作流。
